//! 内核调试覆写状态、临时补丁应用、动作直触与地形/候选池实时诊断快照。

use crate::{
    behavior::{
        ActionWeights, AmbientPoolDebug, Behavior, Context as BehaviorContext,
        DEFAULT_ALLOW_PASS_WITHOUT_EXIT, USE_FIXED_DEV_WEIGHTS, WindowPassMode,
    },
    effect::Effect,
    geom::{Point, Rect, safe_scale},
    stats::{Needs, Personality},
    terrain::{
        APEX_CLEARANCE, JumpEnvelope, MAX_JUMP_HOPS, MIN_STEP_HEIGHT, RouteQuery, SurfaceId,
        USE_FIXED_DEV_ENVELOPE, foot_off_y, plan_jump_routes_with_max_hops, scale_px, win_to_foot,
    },
    time::MonoMs,
};

use super::World;

/// 调试面板允许调整的最大连续跳数上限。
pub const MAX_DEBUG_JUMP_HOPS: usize = 6;

const MIN_BODY_WEIGHT_KG: f32 = 0.5;
const MAX_BODY_WEIGHT_KG: f32 = 30.0;
const MAX_ENVELOPE_PX: f32 = 4000.0;
const MAX_ACTION_WEIGHT: f32 = 1000.0;

/// 仅驻留内存的调试临时覆写与开发期固定开关（绝不写入 `Snapshot` 或配置文件）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugOverrides {
    pub use_fixed_jump_envelope: bool,
    pub use_fixed_action_weights: bool,
    pub window_pass_mode: WindowPassMode,
    pub allow_pass_without_exit: bool,
    pub body_weight_kg: Option<f32>,
    pub mood: Option<f32>,
    pub max_jump_hops: Option<usize>,
    pub up_max_y: Option<f32>,
    pub up_max_dx: Option<f32>,
    pub hop_min_dx: Option<f32>,
    pub hop_max_dx: Option<f32>,
    pub down_max_y: Option<f32>,
    pub down_max_dx: Option<f32>,
    pub weight_walk: Option<f32>,
    pub weight_jump: Option<f32>,
    pub weight_groom: Option<f32>,
    pub weight_yawn: Option<f32>,
    pub weight_idle: Option<f32>,
}

impl Default for DebugOverrides {
    fn default() -> Self {
        Self {
            use_fixed_jump_envelope: USE_FIXED_DEV_ENVELOPE,
            use_fixed_action_weights: USE_FIXED_DEV_WEIGHTS,
            window_pass_mode: WindowPassMode::default(),
            allow_pass_without_exit: DEFAULT_ALLOW_PASS_WITHOUT_EXIT,
            body_weight_kg: None,
            mood: None,
            max_jump_hops: None,
            up_max_y: None,
            up_max_dx: None,
            hop_min_dx: None,
            hop_max_dx: None,
            down_max_y: None,
            down_max_dx: None,
            weight_walk: None,
            weight_jump: None,
            weight_groom: None,
            weight_yawn: None,
            weight_idle: None,
        }
    }
}

/// 调试面板提交的一次原子修改：直接编辑的基础字段 + 临时覆写集合。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugPatch {
    pub needs: Needs,
    pub personality: Personality,
    /// 年龄（月）；`NaN` 或非有限值保留原值。
    pub age_months: f32,
    pub pos: Option<Point>,
    pub overrides: DebugOverrides,
}

/// 地形与高度差实时诊断摘要（含最近一个更高但当前不可达的窗口）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerrainDebugSummary {
    pub support_label: String,
    pub support_y: i32,
    pub foot: Point,
    pub window_platforms: usize,
    pub min_jump_y: i32,
    pub highest_reachable_y: Option<i32>,
    /// 最近一个更高但当前不可达的窗口 `(id, y, gap_px)`，其中 `gap_px = cur_y - p.y`。
    pub nearest_unreachable: Option<(u64, i32, i32)>,
}

fn keep_finite(raw: f32, fallback: f32, lo: f32, hi: f32) -> f32 {
    if raw.is_finite() {
        raw.clamp(lo, hi)
    } else {
        fallback
    }
}

fn opt_finite(raw: Option<f32>, lo: f32, hi: f32) -> Option<f32> {
    raw.filter(|v| v.is_finite()).map(|v| v.clamp(lo, hi))
}

fn sanitize_overrides(raw: DebugOverrides) -> DebugOverrides {
    let min_y = MIN_STEP_HEIGHT + 1.0;
    let hop_min_dx = opt_finite(raw.hop_min_dx, 0.0, MAX_ENVELOPE_PX);
    let mut hop_max_dx = opt_finite(raw.hop_max_dx, 0.0, MAX_ENVELOPE_PX);
    if let (Some(lo), Some(hi)) = (hop_min_dx, hop_max_dx)
        && hi < lo
    {
        hop_max_dx = Some(lo);
    }
    DebugOverrides {
        use_fixed_jump_envelope: raw.use_fixed_jump_envelope,
        use_fixed_action_weights: raw.use_fixed_action_weights,
        window_pass_mode: raw.window_pass_mode,
        allow_pass_without_exit: raw.allow_pass_without_exit,
        body_weight_kg: opt_finite(raw.body_weight_kg, MIN_BODY_WEIGHT_KG, MAX_BODY_WEIGHT_KG),
        mood: opt_finite(raw.mood, -1.0, 1.0),
        max_jump_hops: raw.max_jump_hops.map(|h| h.clamp(1, MAX_DEBUG_JUMP_HOPS)),
        up_max_y: opt_finite(raw.up_max_y, min_y, MAX_ENVELOPE_PX),
        up_max_dx: opt_finite(raw.up_max_dx, 0.0, MAX_ENVELOPE_PX),
        hop_min_dx,
        hop_max_dx,
        down_max_y: opt_finite(raw.down_max_y, min_y, MAX_ENVELOPE_PX),
        down_max_dx: opt_finite(raw.down_max_dx, 0.0, MAX_ENVELOPE_PX),
        weight_walk: opt_finite(raw.weight_walk, 0.0, MAX_ACTION_WEIGHT),
        weight_jump: opt_finite(raw.weight_jump, 0.0, MAX_ACTION_WEIGHT),
        weight_groom: opt_finite(raw.weight_groom, 0.0, MAX_ACTION_WEIGHT),
        weight_yawn: opt_finite(raw.weight_yawn, 0.0, MAX_ACTION_WEIGHT),
        weight_idle: opt_finite(raw.weight_idle, 0.0, MAX_ACTION_WEIGHT),
    }
}

impl World {
    /// 当前仅驻留内存的调试临时覆写状态。
    pub fn debug_overrides(&self) -> DebugOverrides {
        self.debug
    }

    /// 未经调试覆写的公式体重（千克）。
    pub fn computed_body_weight_kg(&self) -> f32 {
        self.stats.needs().body_weight_kg()
    }

    /// 当前生效体重（千克，优先使用调试临时覆写）。
    pub fn effective_body_weight_kg(&self) -> f32 {
        self.debug
            .body_weight_kg
            .unwrap_or_else(|| self.computed_body_weight_kg())
    }

    /// 未经调试覆写的公式情绪（`-1.0..=1.0`）。
    pub fn computed_mood(&self) -> f32 {
        self.stats.mood()
    }

    /// 扣除单项覆写后的基准跳跃包络（受 `use_fixed_jump_envelope` 控制）。
    pub fn base_jump_envelope(&self) -> JumpEnvelope {
        if self.debug.use_fixed_jump_envelope {
            JumpEnvelope::DEV_FIXED
        } else {
            JumpEnvelope::from_body(self.effective_body_weight_kg(), self.stats.needs().muscle)
        }
    }

    /// 当前生效的跳跃包络（保证 `hop_max_dx >= hop_min_dx`）。
    pub fn effective_jump_envelope(&self) -> JumpEnvelope {
        let base = self.base_jump_envelope();
        let hop_min_dx = self.debug.hop_min_dx.unwrap_or(base.hop_min_dx);
        let hop_max_dx = self
            .debug
            .hop_max_dx
            .unwrap_or(base.hop_max_dx)
            .max(hop_min_dx);
        JumpEnvelope {
            up_max_y: self.debug.up_max_y.unwrap_or(base.up_max_y),
            up_max_dx: self.debug.up_max_dx.unwrap_or(base.up_max_dx),
            hop_min_dx,
            hop_max_dx,
            down_max_y: self.debug.down_max_y.unwrap_or(base.down_max_y),
            down_max_dx: self.debug.down_max_dx.unwrap_or(base.down_max_dx),
        }
    }

    /// 当前生效的最大连续跳数（`1..=MAX_DEBUG_JUMP_HOPS`，默认 `MAX_JUMP_HOPS`）。
    pub fn effective_max_jump_hops(&self) -> usize {
        self.debug
            .max_jump_hops
            .unwrap_or(MAX_JUMP_HOPS)
            .clamp(1, MAX_DEBUG_JUMP_HOPS)
    }

    /// 扣除单项覆写后的基准自主动作权重（受 `use_fixed_action_weights` 控制）。
    pub fn base_action_weights(&self, now: MonoMs) -> ActionWeights {
        let needs = self.stats.needs();
        let recent_groom = self.behavior.recent_groom_active(now);
        ActionWeights::effective(
            self.debug.use_fixed_action_weights,
            &self.personality,
            &needs,
            self.age_months,
            recent_groom,
        )
    }

    /// 当前生效的自主动作权重（合并单项调试覆写）。
    pub fn effective_action_weights(&self, now: MonoMs) -> ActionWeights {
        let base = self.base_action_weights(now);
        ActionWeights {
            walk: self.debug.weight_walk.unwrap_or(base.walk),
            jump: self.debug.weight_jump.unwrap_or(base.jump),
            groom: self.debug.weight_groom.unwrap_or(base.groom),
            yawn: self.debug.weight_yawn.unwrap_or(base.yawn),
            idle: self.debug.weight_idle.unwrap_or(base.idle),
        }
    }

    /// 导出 5 个自主日常动作的实时门控与归一化概率快照。
    pub fn ambient_pool_debug(&self, now: MonoMs) -> AmbientPoolDebug {
        let ctx = BehaviorContext {
            perception: &self.perception,
            needs: self.stats.needs(),
            personality: self.personality,
            age_months: self.age_months,
            window: Rect::new(self.pos.x, self.pos.y, self.size.x, self.size.y),
            work: self.area(),
            scale: self.scale,
            peers: &self.peers,
            terrain: &self.terrain,
            support: self.support,
            window_terrain: self.window_terrain,
            do_not_disturb: self.do_not_disturb,
            dnd_span: self.dnd_blank_span(),
            jump_envelope: self.effective_jump_envelope(),
            max_jump_hops: self.effective_max_jump_hops(),
            action_weights: self.effective_action_weights(now),
            use_fixed_action_weights: self.debug.use_fixed_action_weights,
            window_pass_mode: self.debug.window_pass_mode,
            allow_pass_without_exit: self.debug.allow_pass_without_exit,
            affect: self.affect,
        };
        self.behavior.ambient_pool_status(now, &ctx)
    }

    /// 汇总当前地形、顶空净空下界 `min_jump_y`、最高可达窗顶与最近不可达更高窗。
    pub fn terrain_debug_summary(&self, now: MonoMs) -> TerrainDebugSummary {
        let rect = self.rect();
        let s = safe_scale(self.scale);
        let foot = win_to_foot(self.pos, &rect, s);
        let area = self.area();
        let min_jump_y = area
            .y
            .saturating_add(foot_off_y(s))
            .saturating_add(scale_px(APEX_CLEARANCE, s));
        let window_platforms = self
            .terrain
            .platforms()
            .iter()
            .filter(|p| !p.id.is_work_floor())
            .count();
        let (support_label, cur_plat) = match self.support {
            Some(SurfaceId::WorkFloor(_)) => ("地面".to_string(), self.support_platform()),
            Some(SurfaceId::WindowTop { id, .. }) => (format!("窗 #{id}"), self.support_platform()),
            None => ("空中".to_string(), None),
        };
        let support_y = cur_plat.map_or(foot.y, |p| p.y);
        let (highest_reachable_y, nearest_unreachable) = if let Some(cur) = cur_plat
            && self.window_terrain
            && !self.do_not_disturb
        {
            let q = RouteQuery {
                terrain: &self.terrain,
                windows: &self.perception.windows,
                cur,
                cur_foot_x: foot.x,
                now,
                require_stable: false,
                env: self.effective_jump_envelope(),
            };
            let routes =
                plan_jump_routes_with_max_hops(q, None, None, self.effective_max_jump_hops());
            let reachable_ids: Vec<SurfaceId> =
                routes.iter().map(|r| r.route.last().target).collect();
            let highest = routes
                .iter()
                .filter(|r| !r.route.last().target.is_work_floor())
                .map(|r| r.route.last().land_y)
                .min();
            let nearest = self
                .terrain
                .platforms()
                .iter()
                .filter_map(|p| {
                    let win_id = p.id.window_id()?;
                    if p.y >= cur.y || reachable_ids.contains(&p.id) {
                        return None;
                    }
                    Some((win_id, p.y, cur.y.saturating_sub(p.y)))
                })
                .min_by_key(|&(id, _, gap)| (gap, id));
            (highest, nearest)
        } else {
            (None, None)
        };
        TerrainDebugSummary {
            support_label,
            support_y,
            foot,
            window_platforms,
            min_jump_y,
            highest_reachable_y,
            nearest_unreachable,
        }
    }

    /// 应用调试面板补丁：非有限输入保留原 `needs`/`personality` 字段并丢弃对应覆写；位置变动时同步校准支撑面。
    pub fn apply_debug_patch(&mut self, patch: DebugPatch) -> Vec<Effect> {
        let cur_n = self.stats.needs();
        let next_n = Needs {
            hunger: keep_finite(patch.needs.hunger, cur_n.hunger, 0.0, 100.0),
            thirst: keep_finite(patch.needs.thirst, cur_n.thirst, 0.0, 100.0),
            fatigue: keep_finite(patch.needs.fatigue, cur_n.fatigue, 0.0, 100.0),
            weight: keep_finite(patch.needs.weight, cur_n.weight, 0.0, 100.0),
            happiness: keep_finite(patch.needs.happiness, cur_n.happiness, 0.0, 100.0),
            health: keep_finite(patch.needs.health, cur_n.health, 0.0, 100.0),
            muscle: keep_finite(patch.needs.muscle, cur_n.muscle, 0.0, 100.0),
        };
        self.stats.restore_needs(next_n);

        let cur_p = self.personality;
        self.personality = Personality {
            temperament: keep_finite(patch.personality.temperament, cur_p.temperament, 0.0, 100.0),
            affectionate: keep_finite(
                patch.personality.affectionate,
                cur_p.affectionate,
                0.0,
                100.0,
            ),
            curious: keep_finite(patch.personality.curious, cur_p.curious, 0.0, 100.0),
        }
        .sanitized();
        self.age_months = keep_finite(
            patch.age_months,
            self.age_months,
            crate::stats::MIN_AGE_MONTHS,
            crate::stats::MAX_AGE_MONTHS,
        );

        self.debug = sanitize_overrides(patch.overrides);
        self.behavior.sync_window_pass_mode(
            self.debug.window_pass_mode,
            self.debug.allow_pass_without_exit,
        );

        let mut effects = Vec::new();
        if self.onboard.is_none()
            && let Some(target) = patch.pos
        {
            let old_pos = self.pos;
            let clamped = self.clamped(target);
            if clamped != old_pos {
                let now = self.last_mono.unwrap_or_default();
                let was_held = self.behavior.is_held();
                self.pos = clamped;
                self.behavior.cancel_occlusion_in_place(now);
                self.behavior.cancel_physical(now);
                self.reset_motion();
                self.calibrate_support_after_restore();
                self.sync_password_cover(now);
                self.current_rig = None;
                if was_held {
                    effects.push(Effect::CaptureMouse { on: false });
                }
                if self.pos != old_pos {
                    effects.push(Effect::MoveWindow { pos: self.pos });
                }
            }
        }
        effects
    }

    /// 清除所有临时调试覆写并恢复开发期固定开关默认值。
    pub fn clear_debug_overrides(&mut self) {
        self.debug = DebugOverrides::default();
        self.behavior.sync_window_pass_mode(
            self.debug.window_pass_mode,
            self.debug.allow_pass_without_exit,
        );
    }

    /// 清空动作/微动作冷却与近期跳跃着陆降权记录。
    pub fn clear_action_cooldowns(&mut self) {
        self.behavior.clear_action_cooldowns();
    }

    /// 供调试面板调用：直接切换至指定常规动画行为，跳过日常条件与冷却；开箱/捂眼/密码框期间拒绝。
    pub fn debug_trigger_behavior(
        &mut self,
        target: Behavior,
        now: MonoMs,
    ) -> Result<Vec<Effect>, &'static str> {
        self.bump_mono(now);
        if self.depart.is_some() {
            return Err("退出演出期间无法触发动作");
        }
        if self.onboard.is_some() {
            return Err("开箱流程中无法触发动作");
        }
        if self.cover.is_active() || self.perception.password_focus {
            return Err("捂眼或密码框聚焦期间无法触发动作");
        }
        self.sync_terrain_only(false, now);
        let res =
            self.with_behavior(|behavior, ctx| behavior.debug_trigger_behavior(target, now, ctx));
        let mut effects = Vec::new();
        if res.is_ok() {
            self.flush_peek_restore(&mut effects);
            self.current_rig = None;
            self.sync_facing();
        }
        res.map(|()| effects)
    }
}
