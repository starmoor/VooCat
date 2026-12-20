//! 互动扩展舞台道具（饭碗、水碗、毛线球、猫抓板与钻纸箱躲猫猫）的真实猫写生姿态与驱动参数采样。

use std::f32::consts::{PI, TAU};

use crate::pose::{BodyMode, Collar, Emotion, Pose, Prop};

use super::{PeekBoxStage, PropKind, encode_peek_box_param};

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
        PropKind::PeekBox => sample_peek_box(PeekBoxStage::Hide, t),
        PropKind::TreatFish => {
            let cyc = (t / 1.2).fract();
            let chew = (t * 3.8 * TAU).sin().max(0.0);
            let nod = (t * 1.9 * TAU).sin();
            pose.mode = BodyMode::Sit;
            pose.prop = Prop::TreatFish;
            pose.emotion = Emotion::Happy;
            pose.body_dx = -12.0;
            pose.body_dy = 2.0 + 1.0 * chew;
            pose.body_squash = 0.96 - 0.02 * chew;
            pose.spine_arch = 0.10;
            pose.body_tilt = 9.0;
            pose.head_dx = 2.0;
            pose.head_dy = 9.5 + 2.2 * chew;
            pose.head_tilt = 15.0 + 4.0 * nod;
            pose.ear_l = -6.0 - 2.0 * chew;
            pose.ear_r = -4.0;
            pose.eye_open = 0.24;
            pose.lower_lid = 0.58;
            pose.gaze_x = 0.36;
            pose.gaze_y = 0.72;
            pose.blush = 0.80;
            pose.mouth_open = 0.34 * chew;
            pose.tongue_out = 0.18 * chew;
            pose.tail_lift = 16.0;
            pose.tail_wag = (t * 1.6 * TAU).sin() * 14.0;
            (pose.sanitized(), cyc)
        }
        PropKind::TreatTube => {
            let cyc = (t / 1.3).fract();
            let lick_wave = (t * 3.4 * TAU).sin();
            let lick = 0.5 + 0.5 * lick_wave;
            let eager = 0.5 + 0.5 * (t * 1.7 * TAU).sin();
            pose.mode = BodyMode::Sit;
            pose.prop = Prop::TreatTube;
            pose.emotion = Emotion::Happy;
            pose.body_dx = -13.5 + 1.2 * eager;
            pose.body_dy = 1.5 + 0.6 * lick;
            pose.body_squash = 0.96 - 0.02 * lick;
            pose.spine_arch = 0.08;
            pose.body_tilt = 10.5 + 1.5 * eager;
            pose.head_dx = 5.5 + 1.2 * lick;
            pose.head_dy = 3.0 - 1.4 * lick;
            pose.head_tilt = -4.0 + 4.0 * lick;
            pose.ear_l = 8.0 + 2.0 * eager;
            pose.ear_r = 10.0 + 2.0 * eager;
            pose.eye_open = 0.36;
            pose.lower_lid = 0.54;
            pose.gaze_x = 0.78;
            pose.gaze_y = 0.14;
            pose.blush = 0.90;
            pose.mouth_open = 0.28 * lick;
            pose.tongue_out = 0.94 * lick;
            pose.lick_phase = lick_wave * 1.2;
            pose.paw_lift = [4.0 * lick, 4.0 * lick];
            pose.paw_spread = 0.38;
            pose.tail_lift = 20.0;
            pose.tail_wag = (t * 2.6 * TAU).sin() * 24.0;
            (pose.sanitized(), cyc)
        }
        _ => (pose, 0.0),
    }
}

/// 为「钻纸箱躲猫猫」三段演出态采样猫体姿态与 `PropPhase::Active` 驱动参数。
///
/// - `Hide`：蹲藏在瓦楞纸箱内，仅露出毛茸茸的耳朵、灵动眨动的双眼与半张小脸。
/// - `Swat`：鼠标靠近箱口时微微探头，配合前景箱口探爪拍人。
/// - `Pop`：纵身惊喜蹦出，伴随纸箱压扁回弹晃动与箱口惊喜星芒。
pub fn sample_peek_box(stage: PeekBoxStage, t_sec: f32) -> (Pose, f32) {
    let t = if t_sec.is_finite() {
        t_sec.max(0.0)
    } else {
        0.0
    };
    let mut pose = Pose {
        mode: BodyMode::Sit,
        prop: Prop::PeekBox,
        collar: Collar::FishTag,
        body_dx: -26.0,
        head_dx: -4.0,
        ..Pose::default()
    };
    let param = match stage {
        PeekBoxStage::Hide => {
            let progress = (t / 1.4).fract();
            let peek = 0.5 + 0.5 * (progress * TAU).sin();
            let ear_twitch = (progress * TAU * 2.0).sin();
            // 多数时刻睁大好奇圆眼，在 0.72..0.88 区间自然轻眨一次
            let blink_open = if (0.72..=0.88).contains(&progress) {
                let b = ((progress - 0.72) / 0.16 * PI).sin();
                (1.0 - 0.85 * b).clamp(0.12, 1.0)
            } else {
                1.0
            };
            pose.emotion = Emotion::Curious;
            pose.body_dy = 22.0 + 3.0 * (1.0 - peek);
            pose.body_squash = 0.92;
            pose.head_dy = 9.0 - 4.0 * peek;
            pose.head_tilt = -3.0 + 6.0 * (progress * TAU).cos();
            pose.ear_l = 8.0 + 6.0 * ear_twitch.max(0.0);
            pose.ear_r = 6.0 - 5.0 * (-ear_twitch).max(0.0);
            pose.eye_open = blink_open;
            pose.pupil_scale = 1.24;
            pose.gaze_x = 0.35 * (progress * TAU).sin();
            pose.gaze_y = -0.10;
            pose.blush = 0.58;
            pose.tail_lift = -18.0;
            pose.tail_wag = 6.0 * (progress * TAU).sin();
            encode_peek_box_param(PeekBoxStage::Hide, progress)
        }
        PeekBoxStage::Swat => {
            let progress = (t / 0.9).fract();
            let strike = (progress * PI).sin().max(0.0);
            pose.emotion = Emotion::Curious;
            pose.body_dy = 17.0 - 2.0 * strike;
            pose.body_tilt = 5.0 * strike;
            pose.head_dy = 3.0 - 2.5 * strike;
            pose.head_tilt = 6.5 * strike;
            pose.ear_l = 10.0 * strike;
            pose.ear_r = -4.0 * strike;
            pose.eye_open = 1.0;
            pose.pupil_scale = 1.32;
            pose.gaze_x = 0.65;
            pose.gaze_y = -0.12;
            pose.blush = 0.66;
            pose.mouth_open = 0.12 * strike;
            pose.tail_lift = -10.0;
            pose.tail_wag = 14.0 * strike;
            encode_peek_box_param(PeekBoxStage::Swat, progress)
        }
        PeekBoxStage::Pop => {
            let progress = (t / 1.0).clamp(0.0, 1.0);
            // 0..0.42 快速跃起，0.42..1.0 滞空回落并保持俏皮高姿
            let jump = if progress < 0.42 {
                let u = progress / 0.42;
                1.0 - (1.0 - u) * (1.0 - u)
            } else {
                let u = (progress - 0.42) / 0.58;
                1.0 - 0.32 * u * u
            };
            pose.emotion = Emotion::Happy;
            pose.body_dy = 12.0 - 13.0 * jump;
            pose.body_squash = 0.96 + 0.10 * jump;
            pose.limb_stretch = 0.22 * jump;
            pose.spine_arch = -0.12 * jump;
            pose.head_dy = -jump;
            pose.head_tilt = -4.0 * (progress * TAU).sin();
            pose.ear_l = 10.0 * jump;
            pose.ear_r = 10.0 * jump;
            pose.eye_open = 1.0;
            pose.pupil_scale = 1.26;
            pose.gaze_x = 0.12;
            pose.gaze_y = -0.18;
            pose.blush = 0.85;
            pose.mouth_open = 0.36 * jump;
            pose.paw_lift = [14.0 * jump, 12.0 * jump];
            pose.paw_spread = 0.80 * jump;
            pose.tail_lift = -16.0;
            pose.tail_wag = 6.0 * (progress * TAU).sin();
            encode_peek_box_param(PeekBoxStage::Pop, progress)
        }
    };
    (pose.sanitized(), param)
}
