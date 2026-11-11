//! 运行时表情混合器：将三元瞬时情绪 `Affect`、当前主行为、微动作与疲劳状态
//! 合成到连续眉眼通道（`brow_press` / `brow_tilt` / `lower_lid`），交由 `RigBlender` 平滑过渡。

use crate::{
    affect::Affect,
    behavior::Behavior,
    pose::{Emotion, Pose},
};

use super::World;

/// 低于该阈值的瞬时情绪或输出分量视为平静归零，避免浮点尾数扰动默认中性脸。
const AFFECT_DEADZONE: f32 = 0.05;
const OUTPUT_EPS: f32 = 1e-3;
/// 疲劳达到该阈值后开始呈现轻度犯困眼睑低垂（默认初始疲劳为 20，平静空闲严格归零）。
const SLEEPY_FATIGUE_START: f32 = 70.0;

impl World {
    /// 在 `raw_pose` 末尾叠加运行时连续眉眼目标值。
    /// 平静空闲（`Affect` 全零且 `Idle`/`Walk` 无特殊微动作与高疲劳）保持 `(0.0, 0.0, 0.0)`。
    pub(super) fn apply_expression(&self, pose: &mut Pose) {
        if pose.emotion == Emotion::Panic {
            return;
        }
        let (dp, dt, dl) = compute_expression(
            self.affect,
            self.behavior.current,
            self.stats.needs().fatigue,
            pose,
        );
        if dp.abs() >= OUTPUT_EPS {
            pose.brow_press = (pose.brow_press + dp).clamp(-0.85, 0.85);
        }
        if dt.abs() >= OUTPUT_EPS {
            pose.brow_tilt = (pose.brow_tilt + dt).clamp(-0.85, 0.85);
        }
        if dl >= OUTPUT_EPS {
            pose.lower_lid = (pose.lower_lid + dl).clamp(0.0, 0.75);
        }
    }
}

/// 纯函数：根据瞬时情绪、当前行为、疲劳度与基础姿态特征计算 `(brow_press, brow_tilt, lower_lid)` 增量。
fn compute_expression(
    affect: Affect,
    behavior: Behavior,
    fatigue: f32,
    pose: &Pose,
) -> (f32, f32, f32) {
    let a = affect.sanitized();
    let mut press = 0.0f32;
    let mut tilt = 0.0f32;
    let mut lower = 0.0f32;

    // 1. 行为与情绪姿态基线
    match behavior {
        Behavior::Knead => {
            lower += 0.48;
        }
        Behavior::Nuzzle => {
            lower += 0.36;
        }
        Behavior::Held => {
            // 顺从拎起保持 dangle=1.0/spine_arch=-0.18/fur_puff=0.0；`ScruffStruggle` 会拉高 fur_puff 并弓背收腿。
            let struggling = pose.fur_puff > 0.25 || (pose.dangle < 0.75 && pose.spine_arch > 0.0);
            if struggling {
                press += 0.48;
                tilt += 0.62;
            } else {
                press += 0.16;
                tilt -= 0.36;
            }
        }
        Behavior::Drop => {
            press += 0.14;
            tilt -= 0.32;
        }
        Behavior::Peek => {
            press -= 0.30;
        }
        Behavior::ChaseCursor => {
            press += 0.32;
            tilt += 0.28;
        }
        Behavior::Pounce => {
            press += 0.36;
            tilt += 0.32;
        }
        Behavior::Yawn => {
            press += 0.26;
            lower += 0.24;
        }
        Behavior::Idle | Behavior::Watch => {
            // `HeadTilt` 微动作会令头部明显歪斜（±7.5°~9°），轻度挑眉强化好奇神态。
            if pose.head_tilt.abs() > 2.5 {
                press -= 0.30;
            }
        }
        Behavior::Sleep
        | Behavior::Walk
        | Behavior::ChasePeer
        | Behavior::Type
        | Behavior::Stretch
        | Behavior::Greet
        | Behavior::Groom
        | Behavior::Jump => {}
    }

    // 2. 离散情绪标签补充（如开心/好奇/困倦）
    match pose.emotion {
        Emotion::Happy => {
            lower = lower.max(0.38);
        }
        Emotion::Curious
            if !matches!(
                behavior,
                Behavior::Held | Behavior::Drop | Behavior::ChaseCursor | Behavior::Pounce
            ) =>
        {
            press = press.min(-0.28);
        }
        Emotion::Sleepy => {
            press = press.max(0.24);
            lower = lower.max(0.22);
        }
        Emotion::Curious | Emotion::Neutral | Emotion::Panic => {}
    }

    // 3. 疲劳偏高时的轻度半睁犯困感（深睡、扑跃、追逐或被拎起时不叠加）
    if fatigue.is_finite()
        && fatigue > SLEEPY_FATIGUE_START
        && !matches!(
            behavior,
            Behavior::Sleep
                | Behavior::ChaseCursor
                | Behavior::Pounce
                | Behavior::Held
                | Behavior::Drop
                | Behavior::Jump
        )
    {
        let sleepy = ((fatigue - SLEEPY_FATIGUE_START) / 30.0).clamp(0.0, 1.0);
        press = press.max(sleepy * 0.28);
        lower = lower.max(sleepy * 0.26);
    }

    // 4. 三元瞬时情绪 `Affect` 连续叠加（愤怒倒八压眼、惊恐八字委屈、开心温和眯笑）
    if a.anger > AFFECT_DEADZONE {
        press += a.anger * 0.54;
        tilt += a.anger * 0.70;
    }
    if a.fear > AFFECT_DEADZONE {
        press += a.fear * 0.22;
        tilt -= a.fear * 0.44;
    }
    if a.joy > AFFECT_DEADZONE {
        lower += a.joy * 0.52;
    }

    let snap = |v: f32| if v.abs() < OUTPUT_EPS { 0.0 } else { v };
    (
        snap(press.clamp(-0.85, 0.85)),
        snap(tilt.clamp(-0.85, 0.85)),
        snap(lower.clamp(0.0, 0.75)),
    )
}
