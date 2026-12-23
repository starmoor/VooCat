//! 双槽位过程微动作运行时：精确竞争泊松采样、三段包络、通道互斥与槽位调度。
//! 子模块导航：类型与规格 `types`、泊松采样与调制 `sample`。

mod sample;
mod types;
pub use types::{
    ActiveMicro, BlendMode, Envelope, MICRO_COUNT, MICRO_GROUP_COUNT, MicroGroup, MicroId,
    MicroSpec,
};
pub(super) use types::{MicroContext, MicroTick};

use crate::{pose::Pose, stats::bonding::HeldWeightMod};

use super::{
    Behavior,
    geom::local_to_pose_gaze_x,
    spec::{ChannelMask, GazeOverride},
    state::CooldownBook,
};

/// 细节槽位全局组冷却（1.2 秒）。
pub const DETAIL_GROUP_COOLDOWN_MS: u64 = 1200;
/// 表现槽位常规全局组冷却（4.0 秒）。
pub const EXPRESSIVE_GROUP_COOLDOWN_MS: u64 = 4000;
/// 表现槽位在 `Held` 宿主下的较短组冷却（1.8 秒），避免刚拎起久无反应。
pub const EXPRESSIVE_HELD_GROUP_COOLDOWN_MS: u64 = 1800;

/// 独立于 `Anim`/`Gaze`/`Behavior`/`Personality` 的微动作 RNG 派生盐值。
const MICRO_RNG_SALT: u64 = 0xD6E8_FEB8_6659_FD93;

/// 双槽位微动作调度器（独立 RNG 流，零堆分配）。
#[derive(Debug, Clone)]
pub struct MicroRunner {
    pub detail_slot: Option<ActiveMicro>,
    pub expressive_slot: Option<ActiveMicro>,
    drag_shake: f32,
    held_weight_mod: HeldWeightMod,
    rng: u64,
}

impl MicroRunner {
    /// 从实例 `seed` 经 `(seed ^ MICRO_RNG_SALT) | 1` 派生独立 RNG 流。
    pub fn new(seed: u64) -> Self {
        Self {
            detail_slot: None,
            expressive_slot: None,
            drag_shake: 0.0,
            held_weight_mod: HeldWeightMod {
                curl_mult: 1.0,
                struggle_mult: 1.0,
            },
            rng: (seed ^ MICRO_RNG_SALT) | 1,
        }
    }

    /// 同步长期信任对被拎起微动作（`HeldCurl` / `ScruffStruggle`）的权重倍率。
    pub(super) fn set_held_weight_mod(&mut self, weight_mod: HeldWeightMod) {
        self.held_weight_mod = HeldWeightMod {
            curl_mult: if weight_mod.curl_mult.is_finite() {
                weight_mod.curl_mult.clamp(0.1, 4.0)
            } else {
                1.0
            },
            struggle_mult: if weight_mod.struggle_mult.is_finite() {
                weight_mod.struggle_mult.clamp(0.1, 4.0)
            } else {
                1.0
            },
        };
    }

    /// 同步拖拽剧烈甩动强度（`0.0..=1.0`），用于提高 `Held` 下挣扎微动作权重。
    pub(super) fn set_drag_shake(&mut self, intensity: f32) {
        self.drag_shake = if intensity.is_finite() {
            intensity.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    /// 立即清空两个槽位（用于隐私捂眼、开箱切换或强制重置）。
    pub fn clear(&mut self) {
        self.detail_slot = None;
        self.expressive_slot = None;
    }

    /// 宿主切换时立即清除不再允许挂载于 `host` 的槽位。
    pub fn sync_host(&mut self, host: Behavior) {
        if self
            .detail_slot
            .is_some_and(|m| !m.id.spec().hosts.contains(host))
        {
            self.detail_slot = None;
        }
        if self
            .expressive_slot
            .is_some_and(|m| !m.id.spec().hosts.contains(host))
        {
            self.expressive_slot = None;
        }
    }

    /// 当前是否有任意活跃微动作。
    pub fn has_active(&self) -> bool {
        self.detail_slot.is_some() || self.expressive_slot.is_some()
    }

    /// 强制在对应槽位立即启动指定微动作（绕过冷却与泊松采样，供测试与 `sim-micro` 使用）；若与另一槽位通道冲突则清掉另一槽位。
    pub fn force_start(&mut self, id: MicroId, variant: Option<u8>) -> ActiveMicro {
        let spec = id.spec();
        let active = ActiveMicro {
            id,
            elapsed_ms: 0,
            variant: variant.unwrap_or_else(|| (self.next_rand() % 6) as u8),
        };
        match spec.group {
            MicroGroup::Detail => {
                if self
                    .expressive_slot
                    .is_some_and(|m| m.id.spec().channels.intersects(spec.channels))
                {
                    self.expressive_slot = None;
                }
                self.detail_slot = Some(active);
            }
            MicroGroup::Expressive => {
                if self
                    .detail_slot
                    .is_some_and(|m| m.id.spec().channels.intersects(spec.channels))
                {
                    self.detail_slot = None;
                }
                self.expressive_slot = Some(active);
            }
        }
        active
    }

    /// 推进双槽位计时，并在空槽位执行竞争泊松抽样。
    pub(super) fn tick(
        &mut self,
        ctx: &MicroContext<'_>,
        cooldowns: &mut CooldownBook,
    ) -> MicroTick {
        self.sync_host(ctx.host);
        if !ctx.near_window_ledge
            && self
                .detail_slot
                .is_some_and(|m| m.id == MicroId::LedgeDangle)
        {
            self.detail_slot = None;
        }
        let dt_clamped = ctx.dt_ms.min(250);
        sample::advance_slot(&mut self.detail_slot, dt_clamped);
        sample::advance_slot(&mut self.expressive_slot, dt_clamped);
        if dt_clamped == 0 {
            return MicroTick::default();
        }
        let dt_sec = dt_clamped as f64 / 1000.0;
        let triggered_detail = self.try_fill_slot(MicroGroup::Detail, dt_sec, ctx, cooldowns);
        let triggered_expressive =
            self.try_fill_slot(MicroGroup::Expressive, dt_sec, ctx, cooldowns);
        MicroTick {
            triggered_detail,
            triggered_expressive,
        }
    }

    fn try_fill_slot(
        &mut self,
        group: MicroGroup,
        dt_sec: f64,
        ctx: &MicroContext<'_>,
        cooldowns: &mut CooldownBook,
    ) -> Option<MicroId> {
        let (is_empty, other_slot) = match group {
            MicroGroup::Detail => (self.detail_slot.is_none(), self.expressive_slot),
            MicroGroup::Expressive => (self.expressive_slot.is_none(), self.detail_slot),
        };
        if !is_empty || !cooldowns.is_micro_group_ready(group, ctx.now) {
            return None;
        }
        let other = other_slot.map_or(ChannelMask::NONE, |m| m.id.spec().channels);
        let id = self.try_spawn(group, other, dt_sec, ctx, cooldowns)?;
        let active = ActiveMicro {
            id,
            elapsed_ms: 0,
            variant: (self.next_rand() % 6) as u8,
        };
        let group_cd = match group {
            MicroGroup::Detail => {
                self.detail_slot = Some(active);
                DETAIL_GROUP_COOLDOWN_MS
            }
            MicroGroup::Expressive => {
                self.expressive_slot = Some(active);
                if ctx.host == Behavior::Held {
                    EXPRESSIVE_HELD_GROUP_COOLDOWN_MS
                } else {
                    EXPRESSIVE_GROUP_COOLDOWN_MS
                }
            }
        };
        cooldowns.set_micro_cooldown(id, ctx.now, id.spec().cooldown_ms);
        cooldowns.set_micro_group_cooldown(group, ctx.now, group_cd);
        Some(id)
    }

    /// 若当前微动作需要临时定向视线，返回折算到 `Pose::gaze_x` 约定后的 `Some(GazeOverride)`。
    pub fn gaze_override(&self, facing_left: bool, hind_antenna: f32) -> Option<GazeOverride> {
        if let Some(active) = self.expressive_slot
            && active.weight() > 0.15
        {
            match active.id {
                MicroId::TailGlance => {
                    return Some(GazeOverride::Fixed(
                        local_to_pose_gaze_x(-0.88, facing_left, hind_antenna),
                        0.35,
                    ));
                }
                MicroId::GroomPause => {
                    return Some(GazeOverride::Fixed(
                        local_to_pose_gaze_x(0.82, facing_left, hind_antenna),
                        -0.10,
                    ));
                }
                _ => {}
            }
        }
        if let Some(active) = self.detail_slot
            && active.id == MicroId::LedgeDangle
            && active.weight() > 0.15
        {
            let (lx, ly) = match active.variant % 3 {
                0 => (0.52, 0.68),
                1 => (0.46, 0.78),
                _ => (0.38, 0.62),
            };
            return Some(GazeOverride::Fixed(
                local_to_pose_gaze_x(lx, facing_left, hind_antenna),
                ly,
            ));
        }
        None
    }

    /// 将当前活跃微动作叠加到 `Pose` 上（应在 `Pose::sanitized()` 之前调用）。
    pub fn apply(&self, pose: &mut Pose) {
        if let Some(m) = self.detail_slot {
            super::micro_poses::apply_micro(m, pose);
        }
        if let Some(m) = self.expressive_slot {
            super::micro_poses::apply_micro(m, pose);
        }
    }

    fn next_rand(&mut self) -> u64 {
        crate::xorshift64(&mut self.rng)
    }

    fn next_unit_f64(&mut self) -> f64 {
        crate::next_unit_f64(&mut self.rng)
    }
}
