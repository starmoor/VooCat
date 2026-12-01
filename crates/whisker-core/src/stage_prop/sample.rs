//! 互动扩展舞台道具（饭碗、水碗、毛线球、猫抓板）的真实猫写生姿态与驱动参数采样。

use std::f32::consts::TAU;

use crate::pose::{BodyMode, Collar, Emotion, Pose, Prop};

use super::PropKind;

/// 为 4 种互动扩展道具（饭碗、水碗、毛线球、猫抓板）采样真实猫写生姿态与道具驱动参数。
/// 返回 `(pose, prop_param)`；非这 4 种互动道具时返回默认站姿与 `0.0`。
pub fn sample_interactive_prop(kind: PropKind, t_sec: f32) -> (Pose, f32) {
    let t = if t_sec.is_finite() {
        t_sec.max(0.0)
    } else {
        0.0
    };
    let mut pose = Pose {
        collar: Collar::FishTag,
        ..Pose::default()
    };
    match kind {
        PropKind::FoodBowl => {
            let phase = (t * 2.2 * TAU).sin();
            let nibble = 0.5 + 0.5 * phase;
            let chew = (t * 4.4 * TAU).sin().max(0.0);
            pose.mode = BodyMode::Stand;
            pose.prop = Prop::FoodBowl;
            pose.emotion = Emotion::Happy;
            pose.body_dx = -10.0;
            pose.body_dy = 4.0 + 1.2 * nibble;
            pose.body_squash = 0.94 - 0.03 * nibble;
            pose.spine_arch = 0.14;
            pose.body_tilt = 12.0;
            pose.head_dx = -1.0;
            pose.head_dy = 14.0 + 3.2 * nibble;
            pose.head_tilt = 20.0 + 4.5 * nibble;
            pose.ear_l = -10.0 - 2.0 * nibble;
            pose.ear_r = -6.0;
            pose.eye_open = 0.35;
            pose.gaze_x = 0.35;
            pose.gaze_y = 0.85;
            pose.blush = 0.65;
            pose.mouth_open = 0.38 * chew;
            pose.tongue_out = 0.22 * chew;
            pose.tail_lift = 14.0;
            pose.tail_wag = (t * 1.4 * TAU).sin() * 14.0;
            (pose.sanitized(), nibble)
        }
        PropKind::WaterBowl => {
            let lap_wave = (t * 2.6 * TAU).sin();
            let lap = 0.5 + 0.5 * lap_wave;
            let ripple = (t * 1.3).fract();
            pose.mode = BodyMode::Stand;
            pose.prop = Prop::WaterBowl;
            pose.emotion = Emotion::Happy;
            pose.body_dx = -10.0;
            pose.body_dy = 5.0;
            pose.body_squash = 0.93;
            pose.spine_arch = 0.16;
            pose.body_tilt = 13.0;
            pose.head_dx = -1.0;
            pose.head_dy = 15.0 + 2.5 * lap;
            pose.head_tilt = 22.0 + 3.0 * lap;
            pose.ear_l = -8.0;
            pose.ear_r = -5.0;
            pose.eye_open = 0.42;
            pose.gaze_x = 0.30;
            pose.gaze_y = 0.88;
            pose.blush = 0.45;
            pose.tongue_out = 0.92 * lap;
            pose.lick_phase = lap_wave * 1.2;
            pose.mouth_open = 0.16 * lap;
            pose.tail_lift = 8.0;
            pose.tail_wag = (t * 1.1 * TAU).sin() * 9.0;
            (pose.sanitized(), ripple)
        }
        PropKind::YarnBall => {
            let roll = 0.5 + 0.5 * (t * 0.9 * TAU).sin();
            let bat = (t * 1.8 * TAU).sin().max(0.0);
            pose.mode = BodyMode::Sit;
            pose.prop = Prop::YarnBall;
            pose.emotion = Emotion::Curious;
            pose.body_dx = -8.0;
            pose.body_dy = 1.0;
            pose.body_tilt = 7.0 + 3.0 * bat;
            pose.spine_arch = -0.10;
            pose.head_dx = 2.0 + 3.0 * roll;
            pose.head_dy = 4.5;
            pose.head_tilt = -7.0 + 7.5 * roll;
            pose.ear_l = 8.0 * bat;
            pose.ear_r = -6.0 * (1.0 - bat);
            pose.eye_open = 1.0;
            pose.pupil_scale = 1.28;
            pose.gaze_x = 0.42 + 0.35 * roll;
            pose.gaze_y = 0.65;
            pose.leg_dx = [10.0 * bat, 2.0, 0.0, 0.0];
            pose.leg_lift = [9.0 * bat, 0.0, 0.0, 0.0];
            pose.paw_spread = 0.55 * bat;
            pose.tail_lift = 16.0;
            pose.tail_wag = (t * 1.8 * TAU).sin() * 22.0;
            (pose.sanitized(), roll)
        }
        PropKind::ScratchPost => {
            let cyc = t * 2.1 * TAU;
            let rake_a = 0.5 + 0.5 * cyc.sin();
            let rake_b = 0.5 + 0.5 * (cyc + std::f32::consts::PI).sin();
            pose.mode = BodyMode::Stand;
            pose.prop = Prop::ScratchPost;
            pose.emotion = Emotion::Happy;
            pose.body_dx = -6.0;
            pose.body_dy = 4.0;
            pose.body_squash = 1.0;
            pose.spine_arch = -0.22;
            pose.body_tilt = -8.0;
            pose.head_dx = 3.0;
            pose.head_dy = 3.0;
            pose.head_tilt = -7.0 + 4.0 * rake_a;
            pose.ear_l = 6.0;
            pose.ear_r = 6.0;
            pose.eye_open = 0.78;
            pose.gaze_x = 0.65;
            pose.gaze_y = -0.08;
            pose.leg_dx = [13.0 + 2.5 * rake_a, 10.5 + 2.5 * rake_b, -5.0, -4.0];
            pose.leg_lift = [14.0 + 9.0 * rake_a, 11.0 + 9.0 * rake_b, 0.0, 0.0];
            pose.paw_spread = 0.80;
            pose.tail_lift = 20.0;
            pose.tail_wag = (t * 1.3 * TAU).sin() * 12.0;
            (pose.sanitized(), rake_a)
        }
        _ => (pose, 0.0),
    }
}
