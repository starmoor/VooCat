//! `voocat render --pose` 的静态与手工编排预设姿态表（含基础表情、惊吓、落地与疾冲姿态）。

use whisker_core::pose::{BodyMode, Collar, Emotion, LandingSurface, Pose};

/// 匹配不依赖核心行为采样器的静态/手工编排预设姿态。
pub(super) fn static_pose(name: &str, t_sec: Option<f32>) -> Option<Pose> {
    Some(match name {
        "idle" => Pose::default(),
        "blink" => Pose {
            eye_open: 0.0,
            ..Pose::default()
        },
        "look" => Pose {
            gaze_x: 1.0,
            gaze_y: -0.6,
            ..Pose::default()
        },
        "flip" => Pose {
            flip: true,
            ..Pose::default()
        },
        "squash" => Pose {
            body_squash: 0.7,
            head_dy: 4.0,
            head_tilt: 8.0,
            ..Pose::default()
        },
        "cover" => Pose {
            mode: BodyMode::Sit,
            eye_open: 0.0,
            cover_eyes: 1.0,
            ..Pose::default()
        },
        "peek" => Pose {
            mode: BodyMode::Sit,
            eye_open: 1.0,
            cover_eyes: 0.68,
            cover_peek: 1.0,
            ..Pose::default()
        },
        "sit" => Pose {
            mode: BodyMode::Sit,
            ..Pose::default()
        },
        "lie" => Pose {
            mode: BodyMode::Lie,
            ..Pose::default()
        },
        "call" => Pose {
            mode: BodyMode::Sit,
            hind_antenna: 0.96,
            paw_spread: 0.85,
            head_dip: 0.88,
            tongue_out: 0.85,
            lick_phase: 1.4,
            eye_open: 0.68,
            gaze_x: -0.88,
            gaze_y: 0.88,
            ear_l: -14.0,
            ear_r: -8.5,
            fur_puff: 0.35,
            ..Pose::default()
        },
        "calling" => Pose {
            mode: BodyMode::Sit,
            hind_antenna: 1.0,
            paw_spread: 1.0,
            head_dip: 0.92,
            tongue_out: 0.95,
            lick_phase: 1.8,
            eye_open: 0.0,
            gaze_x: -0.85,
            gaze_y: 0.85,
            ear_l: 14.0,
            ear_r: 11.5,
            fur_puff: 0.4,
            ..Pose::default()
        },
        "panic" => Pose {
            mode: BodyMode::Stand,
            emotion: Emotion::Panic,
            fur_puff: 1.0,
            spine_arch: 0.92,
            body_dy: -10.0,
            ear_l: -26.0,
            ear_r: 26.0,
            eye_open: 1.0,
            pupil_scale: 0.28,
            mouth_open: 0.92,
            paw_spread: 1.0,
            tail_lift: 30.0,
            ground_alpha: 0.8,
            ..Pose::default()
        },
        "panic-run" => Pose {
            mode: BodyMode::Stand,
            emotion: Emotion::Panic,
            fur_puff: 1.0,
            panic_run: 1.0,
            spine_arch: 0.65,
            body_tilt: 14.0,
            body_dy: -6.0,
            body_squash: 1.12,
            leg_dx: [12.0, -12.0, -11.5, 11.5],
            leg_lift: [9.0, 0.0, 0.0, 8.0],
            ear_l: -28.0,
            ear_r: 24.0,
            eye_open: 1.0,
            pupil_scale: 0.32,
            mouth_open: 0.70,
            paw_spread: 1.0,
            tail_lift: 24.0,
            ground_alpha: 0.75,
            landing_dust: 0.65,
            ..Pose::default()
        },
        "landing" => Pose {
            mode: BodyMode::Stand,
            body_squash: 0.82,
            body_dy: 4.0,
            ground_alpha: 1.0,
            landing_dust: 0.85,
            collar: Collar::FishTag,
            ..Pose::default()
        },
        "landing-window" => Pose {
            mode: BodyMode::Stand,
            body_squash: 0.88,
            body_dy: 2.5,
            ground_alpha: 0.78,
            landing_dust: 0.0,
            landing_surface: LandingSurface::Window,
            collar: Collar::FishTag,
            ..Pose::default()
        },
        "collar" => Pose {
            mode: BodyMode::Sit,
            emotion: Emotion::Happy,
            collar: Collar::FishTag,
            blush: 0.85,
            ..Pose::default()
        },
        "dart" => {
            let phase = t_sec.map_or(0.0, |s| (s.max(0.0) * 14.0).sin());
            Pose {
                mode: BodyMode::Stand,
                spine_stretch: 0.92,
                limb_stretch: 0.95,
                neck_stretch: 0.85,
                spine_arch: -0.14,
                body_tilt: 7.5,
                body_squash: 1.06,
                body_dy: -5.5 + phase * 2.0,
                head_dx: 3.5,
                head_dy: 1.5,
                head_tilt: -3.5,
                leg_dx: [
                    12.0 + phase * 3.0,
                    9.0 - phase * 2.5,
                    -12.5 - phase * 3.0,
                    -9.5 + phase * 2.5,
                ],
                leg_lift: [7.0, 4.0, 8.0, 5.0],
                tail_lift: -6.0,
                tail_wag: 8.0 * phase,
                eye_open: 1.0,
                pupil_scale: 1.28,
                paw_spread: 0.65,
                landing_dust: 0.55,
                ground_alpha: 0.72,
                ..Pose::default()
            }
        }
        "expr-glare" => Pose {
            brow_press: 0.58,
            brow_tilt: 0.72,
            ..Pose::default()
        },
        "expr-pout" => Pose {
            brow_press: 0.28,
            brow_tilt: -0.68,
            ..Pose::default()
        },
        "expr-curious" => Pose {
            emotion: Emotion::Curious,
            head_tilt: 8.5,
            brow_press: -0.55,
            ..Pose::default()
        },
        "expr-squint" => Pose {
            emotion: Emotion::Happy,
            blush: 0.85,
            lower_lid: 0.58,
            ..Pose::default()
        },
        _ => return None,
    })
}
