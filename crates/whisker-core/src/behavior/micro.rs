//! 双槽位过程微动作运行时：精确竞争泊松采样、三段包络、通道互斥与槽位调度。

use crate::{
    pose::Pose,
    stats::{Needs, Personality},
    time::MonoMs,
};

use super::{
    Behavior,
    geom::local_to_pose_gaze_x,
    micro_specs::SPECS,
    modulate,
    spec::{AmbientPolicy, BehaviorMask, ChannelMask, GazeOverride},
    state::{CooldownBook, SpeechCue},
};

/// 内置微动作总数，与 `MicroId::index()` 一一对应。
pub const MICRO_COUNT: usize = 11;
/// 微动作槽位组数（`Detail` 与 `Expressive`）。
pub const MICRO_GROUP_COUNT: usize = 2;
/// 细节槽位全局组冷却（1.2 秒）。
pub const DETAIL_GROUP_COOLDOWN_MS: u64 = 1200;
/// 表现槽位常规全局组冷却（4.0 秒）。
pub const EXPRESSIVE_GROUP_COOLDOWN_MS: u64 = 4000;
/// 表现槽位在 `Held` 宿主下的较短组冷却（1.8 秒），避免刚拎起久无反应。
pub const EXPRESSIVE_HELD_GROUP_COOLDOWN_MS: u64 = 1800;

/// 独立于 `Anim`/`Gaze`/`Behavior`/`Personality` 的微动作 RNG 派生盐值。
const MICRO_RNG_SALT: u64 = 0xD6E8_FEB8_6659_FD93;

/// 内置 11 个过程微动作标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MicroId {
    EarTwitch,
    ScruffStruggle,
    HeldCurl,
    Sneeze,
    Stumble,
    TailGlance,
    DreamKick,
    KeyboardMash,
    GroomPause,
    LedgeDangle,
    HeadTilt,
}

impl MicroId {
    /// 全部内置微动作按固定下标顺序排列。
    pub const ALL: [MicroId; MICRO_COUNT] = [
        MicroId::EarTwitch,
        MicroId::ScruffStruggle,
        MicroId::HeldCurl,
        MicroId::Sneeze,
        MicroId::Stumble,
        MicroId::TailGlance,
        MicroId::DreamKick,
        MicroId::KeyboardMash,
        MicroId::GroomPause,
        MicroId::LedgeDangle,
        MicroId::HeadTilt,
    ];

    /// 紧凑数组下标。
    pub const fn index(self) -> usize {
        match self {
            MicroId::EarTwitch => 0,
            MicroId::ScruffStruggle => 1,
            MicroId::HeldCurl => 2,
            MicroId::Sneeze => 3,
            MicroId::Stumble => 4,
            MicroId::TailGlance => 5,
            MicroId::DreamKick => 6,
            MicroId::KeyboardMash => 7,
            MicroId::GroomPause => 8,
            MicroId::LedgeDangle => 9,
            MicroId::HeadTilt => 10,
        }
    }

    /// 静态规格元数据。
    pub const fn spec(self) -> &'static MicroSpec {
        &SPECS[self.index()]
    }

    /// CLI 与控制协议使用的稳定蛇形标识（与 `docs/ACTION_SYSTEM.md` 一致）。
    pub const fn as_str(self) -> &'static str {
        match self {
            MicroId::EarTwitch => "ear_twitch",
            MicroId::ScruffStruggle => "scruff_struggle",
            MicroId::HeldCurl => "held_curl",
            MicroId::Sneeze => "sneeze",
            MicroId::Stumble => "stumble",
            MicroId::TailGlance => "tail_glance",
            MicroId::DreamKick => "dream_kick",
            MicroId::KeyboardMash => "keyboard_mash",
            MicroId::GroomPause => "groom_pause",
            MicroId::LedgeDangle => "ledge_dangle",
            MicroId::HeadTilt => "head_tilt",
        }
    }

    /// 按稳定标识解析微动作枚举（兼容大小写与连字符）。
    pub fn parse(raw: &str) -> Option<Self> {
        let key = raw.trim().to_ascii_lowercase().replace('-', "_");
        Self::ALL.into_iter().find(|id| id.as_str() == key)
    }
}

/// 微动作槽位分组：轻细节与显著插曲互不抢占。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicroGroup {
    Detail,
    Expressive,
}

impl MicroGroup {
    pub const fn index(self) -> usize {
        match self {
            MicroGroup::Detail => 0,
            MicroGroup::Expressive => 1,
        }
    }
}

/// 微动作与主动作姿态的混合方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    /// 在主动作姿态上叠加偏移。
    Additive,
    /// 覆写所占通道；若与宿主 `busy_channels` 重叠则跳过。
    Override,
}

/// 三段线性包络（毫秒）：`attack` 升至 1、`hold` 保持 1、`release` 降至 0。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Envelope {
    pub attack_ms: u32,
    pub hold_ms: u32,
    pub release_ms: u32,
}

impl Envelope {
    pub const fn total_ms(self) -> u64 {
        (self.attack_ms as u64)
            .saturating_add(self.hold_ms as u64)
            .saturating_add(self.release_ms as u64)
    }

    pub fn weight(self, elapsed_ms: u64) -> f32 {
        let a = self.attack_ms as u64;
        let h = self.hold_ms as u64;
        let r = self.release_ms as u64;
        if elapsed_ms < a {
            if a == 0 {
                1.0
            } else {
                (elapsed_ms as f32 / a as f32).clamp(0.0, 1.0)
            }
        } else if elapsed_ms < a.saturating_add(h) {
            1.0
        } else {
            let tail = elapsed_ms.saturating_sub(a.saturating_add(h));
            if r == 0 || tail >= r {
                0.0
            } else {
                (1.0 - tail as f32 / r as f32).clamp(0.0, 1.0)
            }
        }
    }
}

/// 单个微动作的静态只读规格。
#[derive(Debug, Clone, Copy)]
pub struct MicroSpec {
    pub id: MicroId,
    pub group: MicroGroup,
    pub hosts: BehaviorMask,
    pub min_host_elapsed_ms: u64,
    pub channels: ChannelMask,
    pub base_rate_per_sec: f32,
    pub cooldown_ms: u64,
    pub envelope: Envelope,
    pub blend: BlendMode,
    pub speech: Option<SpeechCue>,
    pub allow_in_quiet: bool,
}

/// 单个槽位内正在播放的微动作实例。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveMicro {
    pub id: MicroId,
    pub elapsed_ms: u64,
    pub variant: u8,
}

impl ActiveMicro {
    pub fn weight(self) -> f32 {
        self.id.spec().envelope.weight(self.elapsed_ms)
    }

    pub fn is_finished(self) -> bool {
        self.elapsed_ms >= self.id.spec().envelope.total_ms()
    }
}

/// 推进微动作所需的只读上下文。
pub(super) struct MicroContext<'a> {
    pub host: Behavior,
    pub host_elapsed_ms: u64,
    pub now: MonoMs,
    pub dt_ms: u64,
    pub policy: AmbientPolicy,
    pub personality: &'a Personality,
    pub needs: &'a Needs,
    pub age_months: f32,
    pub activity: f32,
    pub recent_pet_60s: bool,
    pub near_window_ledge: bool,
    pub affect: crate::affect::Affect,
}

/// 单拍推进后新触发的微动作结果。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct MicroTick {
    pub triggered_detail: Option<MicroId>,
    pub triggered_expressive: Option<MicroId>,
}

/// 双槽位微动作调度器（独立 RNG 流，零堆分配）。
#[derive(Debug, Clone)]
pub struct MicroRunner {
    pub detail_slot: Option<ActiveMicro>,
    pub expressive_slot: Option<ActiveMicro>,
    drag_shake: f32,
    rng: u64,
}

impl MicroRunner {
    /// 从实例 `seed` 经 `(seed ^ MICRO_RNG_SALT) | 1` 派生独立 RNG 流。
    pub fn new(seed: u64) -> Self {
        Self {
            detail_slot: None,
            expressive_slot: None,
            drag_shake: 0.0,
            rng: (seed ^ MICRO_RNG_SALT) | 1,
        }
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
        advance_slot(&mut self.detail_slot, dt_clamped);
        advance_slot(&mut self.expressive_slot, dt_clamped);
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

    fn try_spawn(
        &mut self,
        group: MicroGroup,
        other_channels: ChannelMask,
        dt_sec: f64,
        ctx: &MicroContext<'_>,
        cooldowns: &CooldownBook,
    ) -> Option<MicroId> {
        let quiet = ctx.policy == AmbientPolicy::Quiet;
        let host_busy = ctx.host.spec().busy_channels;
        let mut candidates = [(MicroId::EarTwitch, 0.0f32); MICRO_COUNT];
        let mut count = 0usize;
        for id in MicroId::ALL {
            let spec = id.spec();
            if spec.group != group
                || !spec.hosts.contains(ctx.host)
                || ctx.host_elapsed_ms < spec.min_host_elapsed_ms
                || (quiet && !spec.allow_in_quiet)
                || !cooldowns.is_micro_ready(id, ctx.now)
                || spec.channels.intersects(other_channels)
                || (spec.blend == BlendMode::Override && spec.channels.intersects(host_busy))
            {
                continue;
            }
            let mut factor = modulated_factor(id, ctx);
            if id == MicroId::ScruffStruggle && self.drag_shake > 0.0 {
                factor = (factor * (1.0 + 1.8 * self.drag_shake)).min(3.0);
            }
            let rate = spec.base_rate_per_sec * factor;
            if rate.is_finite() && rate > 0.0 {
                candidates[count] = (id, rate);
                count += 1;
            }
        }
        self.sample_candidates(&candidates[..count], dt_sec)
    }

    /// 竞争泊松叠加精确抽样：`P_fire = -expm1(-Lambda * dt_sec)`，非有限或非正速率自动归零。
    pub(super) fn sample_candidates(
        &mut self,
        candidates: &[(MicroId, f32)],
        dt_sec: f64,
    ) -> Option<MicroId> {
        if !dt_sec.is_finite() || dt_sec <= 0.0 || candidates.is_empty() {
            return None;
        }
        let mut lambda_sum = 0.0f64;
        let mut last_valid = None;
        for &(id, rate) in candidates {
            if rate.is_finite() && rate > 0.0 {
                lambda_sum += f64::from(rate);
                last_valid = Some(id);
            }
        }
        let fallback = last_valid?;
        if !lambda_sum.is_finite() || lambda_sum <= 0.0 {
            return None;
        }
        let p_fire = -(-lambda_sum * dt_sec).exp_m1();
        if self.next_unit_f64() >= p_fire {
            return None;
        }
        let target = self.next_unit_f64() * lambda_sum;
        let mut acc = 0.0f64;
        for &(id, rate) in candidates {
            if rate.is_finite() && rate > 0.0 {
                acc += f64::from(rate);
                if target < acc {
                    return Some(id);
                }
            }
        }
        Some(fallback)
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

fn advance_slot(slot: &mut Option<ActiveMicro>, dt_ms: u64) {
    if let Some(active) = slot {
        active.elapsed_ms = active.elapsed_ms.saturating_add(dt_ms);
        if active.is_finished() {
            *slot = None;
        }
    }
}

fn modulated_factor(id: MicroId, ctx: &MicroContext<'_>) -> f32 {
    let lively = ctx.personality.effective_lively(ctx.needs, ctx.age_months);
    let base = match id {
        MicroId::ScruffStruggle => {
            modulate::scruff_struggle_mod(ctx.personality, lively, ctx.needs, ctx.recent_pet_60s)
        }
        MicroId::HeldCurl => modulate::held_curl_mod(ctx.personality, lively, ctx.needs),
        MicroId::TailGlance => modulate::tail_glance_mod(ctx.personality, lively, ctx.needs),
        MicroId::Stumble => modulate::stumble_mod(
            lively,
            ctx.needs,
            matches!(ctx.host, Behavior::ChaseCursor | Behavior::ChasePeer),
        ),
        MicroId::KeyboardMash => modulate::keyboard_mash_mod(lively, ctx.activity),
        MicroId::LedgeDangle => {
            modulate::ledge_dangle_mod(ctx.personality, lively, ctx.near_window_ledge)
        }
        _ => 1.0,
    };
    base * modulate::micro_affect_factor(ctx.affect, id)
}
