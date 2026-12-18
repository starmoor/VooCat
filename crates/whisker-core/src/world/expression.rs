//! 运行时表情混合器：将三元瞬时情绪 `Affect`、当前主行为、微动作、疲劳与饥渴状态
//! 合成到连续眉眼通道（`brow_press` / `brow_tilt` / `lower_lid`）及轻度垂耳/微低头，交由 `RigBlender` 平滑过渡。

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
/// 饥饿达到该阈值后开始呈现轻微垂耳与委屈微姿（默认初始饥饿为 30）。
const HUNGER_DROOP_START: f32 = 70.0;
/// 口渴达到该阈值后开始呈现轻微垂耳与委屈微姿（默认初始口渴为 25）。
const THIRST_DROOP_START: f32 = 75.0;
/// 饥渴满格时的最大单侧外展垂耳角（度，柔和于 `EarFlatten`；`ear_l` 负向、`ear_r` 正向）。
const MAX_NEED_EAR_DROOP_DEG: f32 = 12.0;
/// 饥渴满格时的最大委屈八字眉角增量（叠加到 `brow_tilt` 负向）。
const MAX_NEED_BROW_TILT: f32 = 0.14;
/// 饥渴满格且处于 `Idle`/`Watch` 时的轻微低头凝望偏移（逻辑像素）。
const MAX_NEED_HEAD_DY_PX: f32 = 1.2;

/// 纯函数：根据饥饿与口渴度计算连续垂耳斜坡系数 `[0.0, 1.0]`，非有限输入安全回退 `0.0`。
pub(super) fn need_droop(hunger: f32, thirst: f32) -> f32 {
    let h = if hunger.is_finite() {
        ((hunger - HUNGER_DROOP_START) / 30.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let t = if thirst.is_finite() {
        ((thirst - THIRST_DROOP_START) / 25.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    h.max(t)
}

impl World {
    /// 在 `raw_pose` 末尾叠加运行时连续眉眼与饥渴轻垂耳目标值。
    /// 平静空闲（`Affect` 全零、无高疲劳/高饥渴且无特殊微动作）对默认姿态零扰动。
    pub(super) fn apply_expression(&self, pose: &mut Pose) {
        if pose.emotion == Emotion::Panic {
            return;
        }
        let needs = self.stats.needs();
        let behavior = self.behavior.current;
        let droop = if matches!(
            behavior,
            Behavior::Sleep
                | Behavior::ChaseCursor
                | Behavior::Pounce
                | Behavior::Held
                | Behavior::Drop
                | Behavior::Jump
                | Behavior::Knead
        ) {
            0.0
        } else {
            need_droop(needs.hunger, needs.thirst)
        };
        let (dp, dt, dl) = compute_expression(self.affect, behavior, needs.fatigue, droop, pose);
        if dp.abs() >= OUTPUT_EPS {
            pose.brow_press = (pose.brow_press + dp).clamp(-0.85, 0.85);
        }
        if dt.abs() >= OUTPUT_EPS {
            pose.brow_tilt = (pose.brow_tilt + dt).clamp(-0.85, 0.85);
        }
        if dl >= OUTPUT_EPS {
            pose.lower_lid = (pose.lower_lid + dl).clamp(0.0, 0.75);
        }
        if droop > 0.0 {
            let fin = |v: f32| if v.is_finite() { v } else { 0.0 };
            let ear = droop * MAX_NEED_EAR_DROOP_DEG;
            pose.ear_l = (fin(pose.ear_l) - ear).clamp(-90.0, 90.0);
            pose.ear_r = (fin(pose.ear_r) + ear).clamp(-90.0, 90.0);
            if matches!(behavior, Behavior::Idle | Behavior::Watch) {
                pose.head_dy =
                    (fin(pose.head_dy) + droop * MAX_NEED_HEAD_DY_PX).clamp(-128.0, 128.0);
            }
        }
    }
}

/// 纯函数：根据瞬时情绪、当前行为、疲劳度、饥渴垂耳系数与基础姿态计算 `(brow_press, brow_tilt, lower_lid)` 增量。
fn compute_expression(
    affect: Affect,
    behavior: Behavior,
    fatigue: f32,
    droop: f32,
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

    // 3b. 饥渴偏高时的轻微八字委屈眉角（抑制行为已由调用方将 `droop` 置 0.0）
    if droop > 0.0 {
        tilt -= droop * MAX_NEED_BROW_TILT;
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
