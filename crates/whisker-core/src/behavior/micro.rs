//! 双槽位过程微动作运行时：精确竞争泊松采样、三段包络、通道互斥与 9 个内置微动作姿态曲线。

use crate::{
    mind::FlavorReason,
    pose::Pose,
    stats::{Needs, Personality},
    time::MonoMs,
};

use super::{
    Behavior, modulate,
    spec::{AmbientPolicy, BehaviorMask, ChannelMask, GazeOverride},
    state::{CooldownBook, SpeechCue},
};

/// 内置微动作总数，与 `MicroId::index()` 一一对应。
pub const MICRO_COUNT: usize = 9;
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

/// R9b 内置 9 个过程微动作标识。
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
        }
    }

    /// 静态规格元数据。
    pub const fn spec(self) -> &'static MicroSpec {
        &SPECS[self.index()]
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

const SPECS: [MicroSpec; MICRO_COUNT] = [
    MicroSpec {
        id: MicroId::EarTwitch,
        group: MicroGroup::Detail,
        hosts: BehaviorMask::of(Behavior::Idle)
            .union(BehaviorMask::of(Behavior::Watch))
            .union(BehaviorMask::of(Behavior::Walk))
            .union(BehaviorMask::of(Behavior::Sleep)),
        min_host_elapsed_ms: 0,
        channels: ChannelMask::EARS,
        base_rate_per_sec: 0.14,
        cooldown_ms: 3500,
        envelope: Envelope {
            attack_ms: 50,
            hold_ms: 150,
            release_ms: 60,
        },
        blend: BlendMode::Additive,
        speech: None,
        allow_in_quiet: true,
    },
    MicroSpec {
        id: MicroId::ScruffStruggle,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Held),
        min_host_elapsed_ms: 600,
        channels: ChannelMask::BODY
            .union(ChannelMask::HEAD)
            .union(ChannelMask::EARS)
            .union(ChannelMask::PAWS)
            .union(ChannelMask::HIND)
            .union(ChannelMask::TAIL),
        base_rate_per_sec: 0.28,
        cooldown_ms: 2800,
        envelope: Envelope {
            attack_ms: 120,
            hold_ms: 900,
            release_ms: 180,
        },
        blend: BlendMode::Override,
        speech: Some(SpeechCue {
            reason: FlavorReason::HeldStruggle,
            chance: 0.65,
            cooldown_ms: 90_000,
        }),
        allow_in_quiet: true,
    },
    MicroSpec {
        id: MicroId::HeldCurl,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Held),
        min_host_elapsed_ms: 800,
        channels: ChannelMask::BODY
            .union(ChannelMask::EYES)
            .union(ChannelMask::PAWS)
            .union(ChannelMask::HIND)
            .union(ChannelMask::TAIL),
        base_rate_per_sec: 0.20,
        cooldown_ms: 3500,
        envelope: Envelope {
            attack_ms: 180,
            hold_ms: 1100,
            release_ms: 220,
        },
        blend: BlendMode::Override,
        speech: Some(SpeechCue {
            reason: FlavorReason::HeldCalm,
            chance: 0.25,
            cooldown_ms: 120_000,
        }),
        allow_in_quiet: true,
    },
    MicroSpec {
        id: MicroId::Sneeze,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Idle)
            .union(BehaviorMask::of(Behavior::Walk))
            .union(BehaviorMask::of(Behavior::Groom)),
        min_host_elapsed_ms: 500,
        channels: ChannelMask::BODY
            .union(ChannelMask::HEAD)
            .union(ChannelMask::EYES),
        base_rate_per_sec: 0.012,
        cooldown_ms: 45_000,
        envelope: Envelope {
            attack_ms: 250,
            hold_ms: 200,
            release_ms: 350,
        },
        blend: BlendMode::Additive,
        speech: Some(SpeechCue {
            reason: FlavorReason::Sneeze,
            chance: 0.25,
            cooldown_ms: 120_000,
        }),
        allow_in_quiet: true,
    },
    MicroSpec {
        id: MicroId::Stumble,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Walk)
            .union(BehaviorMask::of(Behavior::ChaseCursor))
            .union(BehaviorMask::of(Behavior::ChasePeer)),
        min_host_elapsed_ms: 300,
        channels: ChannelMask::BODY
            .union(ChannelMask::PAWS)
            .union(ChannelMask::HIND)
            .union(ChannelMask::TAIL),
        base_rate_per_sec: 0.025,
        cooldown_ms: 25_000,
        envelope: Envelope {
            attack_ms: 80,
            hold_ms: 170,
            release_ms: 200,
        },
        blend: BlendMode::Additive,
        speech: Some(SpeechCue {
            reason: FlavorReason::Stumble,
            chance: 0.20,
            cooldown_ms: 150_000,
        }),
        allow_in_quiet: false,
    },
    MicroSpec {
        id: MicroId::TailGlance,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Idle),
        min_host_elapsed_ms: 1500,
        channels: ChannelMask::HEAD
            .union(ChannelMask::TAIL)
            .union(ChannelMask::GAZE),
        base_rate_per_sec: 0.022,
        cooldown_ms: 30_000,
        envelope: Envelope {
            attack_ms: 180,
            hold_ms: 620,
            release_ms: 200,
        },
        blend: BlendMode::Additive,
        speech: Some(SpeechCue {
            reason: FlavorReason::TailGlance,
            chance: 0.12,
            cooldown_ms: 180_000,
        }),
        allow_in_quiet: false,
    },
    MicroSpec {
        id: MicroId::DreamKick,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Sleep),
        min_host_elapsed_ms: 30_000,
        channels: ChannelMask::PAWS
            .union(ChannelMask::HIND)
            .union(ChannelMask::TAIL),
        base_rate_per_sec: 0.028,
        cooldown_ms: 20_000,
        envelope: Envelope {
            attack_ms: 100,
            hold_ms: 420,
            release_ms: 180,
        },
        blend: BlendMode::Additive,
        speech: None,
        allow_in_quiet: true,
    },
    MicroSpec {
        id: MicroId::KeyboardMash,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Type),
        min_host_elapsed_ms: 400,
        channels: ChannelMask::HEAD.union(ChannelMask::PAWS),
        base_rate_per_sec: 0.14,
        cooldown_ms: 6000,
        envelope: Envelope {
            attack_ms: 120,
            hold_ms: 900,
            release_ms: 180,
        },
        blend: BlendMode::Additive,
        speech: Some(SpeechCue {
            reason: FlavorReason::TypeMash,
            chance: 0.18,
            cooldown_ms: 150_000,
        }),
        allow_in_quiet: false,
    },
    MicroSpec {
        id: MicroId::GroomPause,
        group: MicroGroup::Expressive,
        hosts: BehaviorMask::of(Behavior::Groom),
        min_host_elapsed_ms: 2000,
        channels: ChannelMask::HEAD
            .union(ChannelMask::EYES)
            .union(ChannelMask::PAWS)
            .union(ChannelMask::GAZE),
        base_rate_per_sec: 0.10,
        cooldown_ms: 10_000,
        envelope: Envelope {
            attack_ms: 90,
            hold_ms: 760,
            release_ms: 150,
        },
        blend: BlendMode::Override,
        speech: Some(SpeechCue {
            reason: FlavorReason::GroomPause,
            chance: 0.12,
            cooldown_ms: 180_000,
        }),
        allow_in_quiet: true,
    },
];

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
    pub activity: f32,
    pub recent_pet_60s: bool,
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
    rng: u64,
}

impl MicroRunner {
    /// 从实例 `seed` 经 `(seed ^ MICRO_RNG_SALT) | 1` 派生独立 RNG 流。
    pub fn new(seed: u64) -> Self {
        Self {
            detail_slot: None,
            expressive_slot: None,
            rng: (seed ^ MICRO_RNG_SALT) | 1,
        }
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

    /// 推进双槽位计时，并在空槽位执行竞争泊松抽样。
    pub(super) fn tick(
        &mut self,
        ctx: &MicroContext<'_>,
        cooldowns: &mut CooldownBook,
    ) -> MicroTick {
        self.sync_host(ctx.host);
        advance_slot(&mut self.detail_slot, ctx.dt_ms);
        advance_slot(&mut self.expressive_slot, ctx.dt_ms);

        let dt_clamped = ctx.dt_ms.min(250);
        if dt_clamped == 0 {
            return MicroTick::default();
        }
        let dt_sec = dt_clamped as f64 / 1000.0;
        let mut out = MicroTick::default();

        if self.detail_slot.is_none() && cooldowns.is_micro_group_ready(MicroGroup::Detail, ctx.now)
        {
            let other = self
                .expressive_slot
                .map_or(ChannelMask::NONE, |m| m.id.spec().channels);
            if let Some(id) = self.try_spawn(MicroGroup::Detail, other, dt_sec, ctx, cooldowns) {
                let variant = (self.next_rand() % 6) as u8;
                self.detail_slot = Some(ActiveMicro {
                    id,
                    elapsed_ms: 0,
                    variant,
                });
                cooldowns.set_micro_cooldown(id, ctx.now, id.spec().cooldown_ms);
                cooldowns.set_micro_group_cooldown(
                    MicroGroup::Detail,
                    ctx.now,
                    DETAIL_GROUP_COOLDOWN_MS,
                );
                out.triggered_detail = Some(id);
            }
        }

        if self.expressive_slot.is_none()
            && cooldowns.is_micro_group_ready(MicroGroup::Expressive, ctx.now)
        {
            let other = self
                .detail_slot
                .map_or(ChannelMask::NONE, |m| m.id.spec().channels);
            if let Some(id) = self.try_spawn(MicroGroup::Expressive, other, dt_sec, ctx, cooldowns)
            {
                let variant = (self.next_rand() % 6) as u8;
                self.expressive_slot = Some(ActiveMicro {
                    id,
                    elapsed_ms: 0,
                    variant,
                });
                cooldowns.set_micro_cooldown(id, ctx.now, id.spec().cooldown_ms);
                let group_cd = if ctx.host == Behavior::Held {
                    EXPRESSIVE_HELD_GROUP_COOLDOWN_MS
                } else {
                    EXPRESSIVE_GROUP_COOLDOWN_MS
                };
                cooldowns.set_micro_group_cooldown(MicroGroup::Expressive, ctx.now, group_cd);
                out.triggered_expressive = Some(id);
            }
        }
        out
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
            let rate = spec.base_rate_per_sec * modulated_factor(id, ctx);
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

    /// 若当前微动作需要临时定向视线，返回 `Some(GazeOverride)`。
    pub fn gaze_override(&self) -> Option<GazeOverride> {
        let active = self.expressive_slot?;
        if active.weight() <= 0.15 {
            return None;
        }
        match active.id {
            MicroId::TailGlance => Some(GazeOverride::Fixed(-0.88, 0.35)),
            MicroId::GroomPause => Some(GazeOverride::Fixed(0.82, -0.10)),
            _ => None,
        }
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
        (self.next_rand() >> 11) as f64 / (1u64 << 53) as f64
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
    match id {
        MicroId::ScruffStruggle => {
            modulate::scruff_struggle_mod(ctx.personality, ctx.needs, ctx.recent_pet_60s)
        }
        MicroId::HeldCurl => modulate::held_curl_mod(ctx.personality, ctx.needs),
        MicroId::TailGlance => modulate::tail_glance_mod(ctx.personality, ctx.needs),
        MicroId::Stumble => modulate::stumble_mod(
            ctx.personality,
            ctx.needs,
            matches!(ctx.host, Behavior::ChaseCursor | Behavior::ChasePeer),
        ),
        MicroId::KeyboardMash => modulate::keyboard_mash_mod(ctx.personality, ctx.activity),
        _ => 1.0,
    }
}
