//! `ID-40` 高频动作后段第二姿态变体（`WatchCrouch`/`GreetBlink`/`TypeSleepy`/`HeldLong`）采样。

use std::f32::consts::{PI, TAU};

use super::super::{BodyMode, Emotion, Pose, Prop};
use super::{PoseVariant, smooth};

pub(super) fn apply_extra(variant: PoseVariant, t: f32, pose: &mut Pose) {
    match variant {
        PoseVariant::WatchCrouch => {
            let wiggle = (t * TAU / 2.2).sin();
            let tip_twitch = (t * 11.0).sin() * (0.35 + 0.65 * (t * 1.6).sin().abs());
            pose.mode = BodyMode::Stand;
            pose.emotion = Emotion::Curious;
            pose.body_squash = 0.83 + 0.015 * wiggle;
            pose.spine_arch = -0.52;
            pose.body_tilt = 15.0;
            pose.body_dx = -4.0 + wiggle * 0.6;
            pose.body_dy = 10.5;
            // 胸低贴地、头保持水平前锁、耳尖前竖、大瞳孔盯鼠。
            pose.head_dx = 1.5;
            pose.head_dy = 11.5;
            pose.head_tilt = -8.5;
            pose.ear_l = 12.0;
            pose.ear_r = -4.0;
            pose.eye_open = 1.0;
            pose.pupil_scale = 1.38;
            pose.gaze_x = 0.82;
            pose.gaze_y = 0.12;
            pose.leg_dx = [-4.0, -3.5, -10.0, -8.0];
            pose.paw_spread = 0.42;
            pose.tail_lift = 10.0;
            pose.tail_wag = tip_twitch * 18.0;
            pose.blush = 0.22;
            pose.fur_puff = 0.30;
        }
        PoseVariant::GreetBlink => {
            let span = PoseVariant::GreetBlink.default_span_secs();
            let u = (t / span).fract();
            let phase = t * TAU / span;
            let breath = phase.sin();
            // 慢眨眼周期：中段柔和闭合为亲昵弯月，再缓缓回睁。
            let blink = if !(0.22..0.78).contains(&u) {
                0.0
            } else if u < 0.50 {
                smooth((u - 0.22) / 0.28)
            } else {
                1.0 - smooth((u - 0.50) / 0.28)
            };
            pose.mode = BodyMode::Stand;
            pose.emotion = Emotion::Happy;
            pose.body_dx = -4.0;
            pose.body_dy = 2.5 - 0.6 * blink;
            pose.body_squash = 1.02 + 0.02 * breath;
            pose.spine_arch = 0.12 + 0.03 * blink;
            pose.body_tilt = -4.0 - 1.0 * blink;
            pose.head_dx = 1.0;
            pose.head_dy = 3.0 - 1.0 * blink;
            pose.head_tilt = -6.5 - 3.0 * blink + breath * 2.5;
            pose.ear_l = -8.0 - 4.0 * blink;
            pose.ear_r = 8.0 + 4.0 * blink;
            pose.eye_open = 1.0 - 0.94 * blink;
            pose.pupil_scale = 1.15;
            pose.gaze_x = 0.15;
            pose.gaze_y = -0.05;
            pose.tail_lift = 25.0 + 3.0 * blink;
            pose.tail_wag = 18.0 + (phase * 1.5).sin() * 8.0;
            pose.blush = 0.72 + 0.14 * blink;
            pose.fur_puff = 0.26;
        }
        PoseVariant::TypeSleepy => {
            let span = PoseVariant::TypeSleepy.default_span_secs();
            let phase = t * TAU / span;
            let nod = 0.5 - 0.5 * phase.cos();
            let breath = (t * TAU / 4.0).sin();
            let tap_l = (t * 2.6 - PI * 0.85).sin().max(0.0) * 3.2;
            let tap_r = (t * 2.6 + 0.4).sin().max(0.0) * 2.0;
            pose.mode = BodyMode::Sit;
            pose.prop = Prop::Keyboard;
            pose.emotion = Emotion::Sleepy;
            pose.body_dx = -4.5;
            pose.body_dy = 2.0 + 1.1 * nod + 0.35 * breath;
            pose.body_squash = 0.95 - 0.03 * nod + 0.015 * breath;
            pose.spine_arch = 0.30 + 0.10 * nod;
            pose.body_tilt = 7.5 + 3.0 * nod;
            pose.head_dx = 3.5 + 1.5 * nod;
            pose.head_dy = 4.8 + 3.2 * nod + 0.3 * breath;
            pose.head_tilt = 7.0 + 5.5 * nod;
            pose.ear_l = -14.0 - 4.0 * nod;
            pose.ear_r = 12.0 + 3.0 * nod;
            pose.eye_open = 0.42 - 0.18 * nod;
            pose.pupil_scale = 0.86;
            pose.gaze_x = 0.0;
            pose.gaze_y = 0.72;
            pose.paw_lift = [tap_l, tap_r];
            pose.paw_spread = 0.12;
            pose.tail_wag = (t * 1.1).sin() * 3.5;
            pose.blush = 0.58;
            pose.fur_puff = 0.34;
        }
        PoseVariant::HeldLong => {
            let span = PoseVariant::HeldLong.default_span_secs();
            let phase = t * TAU / span;
            let sway = phase.sin();
            let stretch = (phase * 2.0).cos();
            pose.mode = BodyMode::Stand;
            pose.prop = Prop::None;
            pose.emotion = Emotion::Curious;
            // 保持略低于 1.0 的高悬空垂坠，让四肢下垂同时保留轻晃尾与躯干拉长的自然衔接。
            pose.dangle = 0.88;
            pose.body_squash = 1.44 + 0.03 * sway.abs();
            pose.spine_arch = -0.06;
            pose.body_tilt = -12.0 + sway * 1.5;
            pose.body_dx = 2.0 + sway * 1.0;
            pose.body_dy = 15.5 - 0.8 * stretch;
            pose.head_dx = -14.0;
            pose.head_dy = -6.0 + 0.6 * stretch;
            pose.head_tilt = 5.0 + sway * 3.0;
            pose.ear_l = -16.0;
            pose.ear_r = 14.0;
            pose.eye_open = 0.54 - 0.12 * sway.abs();
            pose.pupil_scale = 0.96;
            pose.gaze_x = 0.10 * sway;
            pose.gaze_y = 0.08;
            pose.paw_spread = 0.25;
            pose.tail_lift = -10.0;
            pose.tail_wag = sway * 16.0;
            pose.blush = 0.55;
            pose.fur_puff = 0.20;
        }
        _ => {}
    }
}
