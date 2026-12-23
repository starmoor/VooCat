//! 内核调试覆写状态、开发期固定开关默认值与参数快照查询。
//! 子模块导航：地形诊断、补丁应用、情绪直写与动作直触 `apply`。

mod apply;

use crate::{
    behavior::{
        ActionWeights, AmbientPoolDebug, Context as BehaviorContext,
        DEFAULT_ALLOW_PASS_WITHOUT_EXIT, USE_FIXED_DEV_WEIGHTS, WindowPassMode,
    },
    geom::{Point, Rect},
    stats::{Needs, Personality},
    terrain::{JumpEnvelope, MAX_JUMP_HOPS, MIN_STEP_HEIGHT, USE_FIXED_DEV_ENVELOPE},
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

    /// 当前生效的自主动作权重（动态模式下叠加 L4 `CapabilityView` 连续调制并合并单项调试覆写）。
    pub fn effective_action_weights(&self, now: MonoMs) -> ActionWeights {
        let raw = self.base_action_weights(now);
        let base = if self.debug.use_fixed_action_weights {
            raw
        } else {
            crate::behavior::apply_capability_to_action_weights(raw, &self.capability_view())
        };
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
}
