//! 照顾互动动作的多变体行为与微动作反馈解析（零外部依赖、完全确定性）。

use crate::{
    affect::Affect,
    stats::{Action, Personality},
    time::MonoMs,
};

use super::{
    Behavior, BehaviorState, Context, MicroId,
    state::{ActionPayload, PlanStep, StepFail},
};

/// 单次照顾互动动作解析出的确定性行为与微动作反馈组合。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CareReaction {
    /// 需要切入的主行为（均满足 `external_allowed`；`None` 表示保持当前非物理宿主并叠加微动作）。
    pub behavior: Option<Behavior>,
    /// 主行为完成后可选排入计划队列的衔接短动作（如伸懒腰后顺势打哈欠）。
    pub follow_up: Option<Behavior>,
    /// 可选叠加的过程微动作（仅当最终宿主位于 `micro.spec().hosts` 中时启动）。
    pub micro: Option<MicroId>,
    /// 变体序号（用于姿态变体与可观测区分）。
    pub variant: u8,
}

fn action_tag(action: Action) -> u64 {
    match action {
        Action::Pet => 1,
        Action::Eat => 2,
        Action::Drink => 3,
        Action::Play => 4,
        Action::Snack => 5,
        Action::Stretch => 6,
    }
}

fn mix_u64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn pick_slot(action: Action, now: MonoMs, affect: Affect, personality: Personality, n: u64) -> u8 {
    let a = affect.sanitized();
    let p = personality.sanitized();
    let joy_q = (a.joy * 100.0).round() as u64;
    let neg_q = (a.fear.max(a.anger) * 100.0).round() as u64;
    let trait_q = ((p.affectionate.round() as u64) << 16)
        ^ ((p.curious.round() as u64) << 8)
        ^ (p.temperament.round() as u64);
    let seed = now.0.wrapping_mul(0x517C_C1B7_2722_0A95)
        ^ action_tag(action).wrapping_mul(0xD6E8_FEB8_6659_FD93)
        ^ (joy_q << 32)
        ^ (neg_q << 24)
        ^ trait_q;
    (mix_u64(seed) % n.max(1)) as u8
}

/// 根据照顾动作、单调时刻（兼容 `MonoMs(0)`）、瞬时情绪与性格确定性解析互动反应变体。
/// 全部 6 个 `Action` 各自覆盖至少 2 种真实猫反应，且均严格使用 `external_allowed` 主行为与合法宿主微动作。
pub fn care_reaction(
    action: Action,
    now: MonoMs,
    affect: Affect,
    personality: Personality,
) -> CareReaction {
    let a = affect.sanitized();
    match action {
        Action::Pet => {
            let slot = if a.joy >= 0.65 && now.0.is_multiple_of(2) {
                0
            } else {
                pick_slot(action, now, a, personality, 3)
            };
            match slot {
                0 => CareReaction {
                    behavior: Some(Behavior::Knead),
                    follow_up: None,
                    micro: None,
                    variant: 0,
                },
                1 => CareReaction {
                    behavior: Some(Behavior::Groom),
                    follow_up: None,
                    micro: Some(MicroId::GroomPause),
                    variant: 1,
                },
                _ => CareReaction {
                    behavior: None,
                    follow_up: None,
                    micro: Some(MicroId::SlowBlink),
                    variant: 2,
                },
            }
        }
        Action::Play => match pick_slot(action, now, a, personality, 3) {
            0 => CareReaction {
                behavior: Some(Behavior::Pounce),
                follow_up: None,
                micro: None,
                variant: 0,
            },
            1 => CareReaction {
                behavior: Some(Behavior::Watch),
                follow_up: None,
                micro: Some(MicroId::EarTwitch),
                variant: 1,
            },
            _ => CareReaction {
                behavior: Some(Behavior::Watch),
                follow_up: None,
                micro: Some(MicroId::ChirpChatter),
                variant: 2,
            },
        },
        Action::Eat => match pick_slot(action, now, a, personality, 3) {
            0 => CareReaction {
                behavior: Some(Behavior::Groom),
                follow_up: None,
                micro: Some(MicroId::NoseLick),
                variant: 0,
            },
            1 => CareReaction {
                behavior: Some(Behavior::Knead),
                follow_up: None,
                micro: None,
                variant: 1,
            },
            _ => CareReaction {
                behavior: Some(Behavior::Groom),
                follow_up: None,
                micro: Some(MicroId::GroomPause),
                variant: 2,
            },
        },
        Action::Drink => match pick_slot(action, now, a, personality, 3) {
            0 => CareReaction {
                behavior: Some(Behavior::Groom),
                follow_up: None,
                micro: Some(MicroId::NoseLick),
                variant: 0,
            },
            1 => CareReaction {
                behavior: None,
                follow_up: None,
                micro: Some(MicroId::NoseLick),
                variant: 1,
            },
            _ => CareReaction {
                behavior: None,
                follow_up: None,
                micro: Some(MicroId::HeadTilt),
                variant: 2,
            },
        },
        Action::Snack => match pick_slot(action, now, a, personality, 3) {
            0 => CareReaction {
                behavior: Some(Behavior::Groom),
                follow_up: None,
                micro: Some(MicroId::GroomPause),
                variant: 0,
            },
            1 => CareReaction {
                behavior: Some(Behavior::Knead),
                follow_up: None,
                micro: None,
                variant: 1,
            },
            _ => CareReaction {
                behavior: None,
                follow_up: None,
                micro: Some(MicroId::TailGlance),
                variant: 2,
            },
        },
        Action::Stretch => match pick_slot(action, now, a, personality, 2) {
            0 => CareReaction {
                behavior: Some(Behavior::Stretch),
                follow_up: None,
                micro: None,
                variant: 0,
            },
            _ => CareReaction {
                behavior: Some(Behavior::Stretch),
                follow_up: Some(Behavior::Yawn),
                micro: None,
                variant: 1,
            },
        },
    }
}

impl BehaviorState {
    /// 执行照顾互动解析出的多变体行为与微动作反馈（物理态与睡眠态下静默跳过，微动作严格校验宿主白名单）。
    pub fn apply_care_reaction(&mut self, reaction: CareReaction, now: MonoMs, ctx: &Context) {
        if self.is_physical() || self.current == Behavior::Sleep {
            return;
        }
        if let Some(behavior) = reaction.behavior {
            self.perform(behavior, now, ctx);
            if let Some(follow) = reaction.follow_up
                && self.current == behavior
                && follow.spec().external_allowed
            {
                // 避免连续触发带衔接动作的照顾指令时向计划队列重复堆积同一后续短动作。
                self.runner.plan.clear();
                let _ = self.runner.plan.push(PlanStep::new(
                    follow,
                    ActionPayload::None,
                    StepFail::Abort,
                ));
            }
        }
        if let Some(micro) = reaction.micro
            && !self.is_physical()
            && micro.spec().hosts.contains(self.current)
        {
            self.micros.force_start(micro, Some(reaction.variant % 6));
        }
    }

    #[cfg(test)]
    pub(crate) fn active_micro_ids(&self) -> (Option<MicroId>, Option<MicroId>) {
        (
            self.micros.detail_slot.map(|m| m.id),
            self.micros.expressive_slot.map(|m| m.id),
        )
    }
}
