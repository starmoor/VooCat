//! 内核调试的地形高度差诊断摘要、临时补丁应用、冷却清空与动画动作直触。

use crate::{
    behavior::Behavior,
    effect::Effect,
    geom::safe_scale,
    stats::{Needs, Personality},
    terrain::{
        APEX_CLEARANCE, RouteQuery, SurfaceId, foot_off_y, plan_jump_routes_with_max_hops,
        scale_px, win_to_foot,
    },
    time::MonoMs,
};

use super::super::World;
use super::{DebugOverrides, DebugPatch, TerrainDebugSummary, keep_finite, sanitize_overrides};

impl World {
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
            boldness: keep_finite(patch.personality.boldness, cur_p.boldness, 0.0, 100.0),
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

    /// 供调试面板与 CLI 调用：直接设置三元瞬时情绪（自动钳位与互斥净化，不修改慢变量 `Needs` 且不写入持久化快照）。
    pub fn debug_set_affect(&mut self, joy: f32, fear: f32, anger: f32) {
        self.affect = crate::affect::Affect { joy, fear, anger }.sanitized();
        self.current_rig = None;
    }

    /// 供调试面板与 CLI 调用：清空瞬时情绪并复原为平静 `Affect::default()`。
    pub fn debug_clear_affect(&mut self) {
        self.affect = crate::affect::Affect::default();
        self.current_rig = None;
    }
}
