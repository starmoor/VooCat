//! `voocat render --pose` 的命名姿态表与多帧条带时长约定，核心动作直接复用 `whisker_core::behavior::sample_preview_pose`。

use std::io;

use whisker_core::{
    behavior::{
        ActionPayload, Behavior, GroomStyle, MicroId, sample_preview_dizzy, sample_preview_pose,
    },
    pose::{
        BodyMode, Collar, Emotion, LandingSurface, Pose, PoseVariant, Prop, sample_pose_variant,
    },
};

/// 供 `voocat render --pose <名> --frames N` 使用的默认采样总时长（秒）。
pub(super) fn default_span_secs(name: &str) -> f32 {
    match name {
        "walk" => 0.85,
        "chase" => 0.60,
        "dart" => 0.45,
        "stretch" => 2.2,
        "stretch-bow" => PoseVariant::StretchBow.default_span_secs(),
        "sleep-loaf" => PoseVariant::SleepLoaf.default_span_secs(),
        "pounce" => 0.80,
        "groom" | "groom-hind" => 2.8,
        "yawn" => 1.4,
        "yawn-big" => PoseVariant::YawnBig.default_span_secs(),
        "pet-nuzzle" => PoseVariant::PetNuzzle.default_span_secs(),
        "knead-bliss" => PoseVariant::KneadBliss.default_span_secs(),
        "watch-crouch" => PoseVariant::WatchCrouch.default_span_secs(),
        "greet-blink" => PoseVariant::GreetBlink.default_span_secs(),
        "type-sleepy" => PoseVariant::TypeSleepy.default_span_secs(),
        "held-long" => PoseVariant::HeldLong.default_span_secs(),
        "struggle" => 1.1,
        "window-peek" => 2.0,
        "type" => 0.90,
        "knead" => 1.90,
        "eat" | "drink" => 1.40,
        "yarn" => 1.20,
        "scratch" => 1.30,
        "depart" | "depart-bed" | "depart-box" => 1.35,
        "dizzy" => 2.4,
        _ => 1.0,
    }
}

/// 若命名姿态对应退出演出主题（`depart` / `depart-bed` / `depart-box`），返回对应主题。
pub(super) fn depart_theme(name: &str) -> Option<whisker_core::depart::DepartTheme> {
    match name {
        "depart" => Some(whisker_core::depart::DepartTheme::Door),
        "depart-bed" => Some(whisker_core::depart::DepartTheme::CatBed),
        "depart-box" => Some(whisker_core::depart::DepartTheme::CardboardBox),
        _ => None,
    }
}

/// 若命名姿态对应互动扩展道具（`eat` / `drink` / `yarn` / `scratch`），返回对应 `PropKind`。
pub(super) fn interactive_prop_kind(name: &str) -> Option<whisker_core::stage_prop::PropKind> {
    use whisker_core::stage_prop::PropKind;
    match name {
        "eat" => Some(PropKind::FoodBowl),
        "drink" => Some(PropKind::WaterBowl),
        "yarn" => Some(PropKind::YarnBall),
        "scratch" => Some(PropKind::ScratchPost),
        _ => None,
    }
}

/// 按名称与可选时刻（秒）构造姿态；关键动作复用内核采样器以防公式漂移。
pub(super) fn named_pose(name: &str, t_sec: Option<f32>) -> io::Result<Pose> {
    let t = t_sec.unwrap_or(0.0).max(0.0);
    Ok(match name {
        "idle" => Pose::default(),
        "blink" => Pose {
            eye_open: 0.0,
            ..Pose::default()
        },
        "walk" => match t_sec {
            Some(_) => {
                sample_preview_pose(Behavior::Walk, ActionPayload::None, t, t * 7.5, 0, None)
            }
            None => Pose {
                leg_dx: [5.0, -4.0, -5.0, 4.0],
                leg_lift: [2.0, 0.0, 0.0, 2.0],
                tail_wag: 30.0,
                body_dy: -1.5,
                ..Pose::default()
            },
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
        "window-peek" => sample_preview_pose(
            Behavior::Peek,
            ActionPayload::None,
            t_sec.unwrap_or(0.4),
            0.0,
            4000,
            None,
        ),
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
        "stretch" => match t_sec {
            Some(_) => {
                sample_preview_pose(Behavior::Stretch, ActionPayload::None, t, 0.0, 2400, None)
            }
            None => Pose {
                mode: BodyMode::Stand,
                spine_arch: -0.68,
                body_tilt: 13.0,
                body_squash: 1.24,
                body_dy: 7.0,
                head_dx: 5.0,
                head_dy: 12.0,
                head_tilt: -8.0,
                leg_dx: [11.5, 11.0, -3.0, -3.0],
                tail_lift: 18.0,
                tail_wag: 22.0,
                eye_open: 0.22,
                paw_spread: 1.0,
                fur_puff: 0.3,
                ..Pose::default()
            },
        },
        "pounce" => sample_preview_pose(
            Behavior::Pounce,
            ActionPayload::None,
            t_sec.unwrap_or(0.45),
            0.0,
            800,
            None,
        ),
        "drag" | "held" => sample_preview_pose(
            Behavior::Held,
            ActionPayload::Held { struggled: false },
            0.0,
            0.0,
            5000,
            None,
        ),
        "drop" => sample_preview_pose(
            Behavior::Drop,
            ActionPayload::Drop {
                vx: 0.0,
                vy: 200.0,
                start_y: 0,
                from_struggle: false,
                landing_ms: None,
                impact: 0.0,
            },
            0.0,
            0.0,
            2000,
            None,
        ),
        "chase" => match t_sec {
            Some(_) => sample_preview_pose(
                Behavior::ChaseCursor,
                ActionPayload::None,
                t,
                t * 11.0,
                0,
                None,
            ),
            None => Pose {
                mode: BodyMode::Stand,
                spine_arch: -0.22,
                body_tilt: 9.5,
                body_squash: 1.14,
                body_dy: -6.0,
                head_dx: 4.5,
                head_dy: 2.0,
                head_tilt: -4.0,
                ear_l: -14.0,
                ear_r: -10.0,
                leg_dx: [10.5, 8.5, -10.0, -8.0],
                leg_lift: [7.5, 5.5, 6.5, 4.5],
                tail_lift: -4.0,
                tail_wag: 26.0,
                eye_open: 1.0,
                pupil_scale: 1.32,
                fur_puff: 0.28,
                paw_spread: 0.55,
                ..Pose::default()
            },
        },
        "type" => match t_sec {
            Some(_) => {
                let mut p =
                    sample_preview_pose(Behavior::Type, ActionPayload::None, t, t * 14.0, 0, None);
                p.collar = Collar::FishTag;
                p
            }
            None => Pose {
                mode: BodyMode::Sit,
                prop: Prop::Keyboard,
                spine_arch: 0.14,
                body_tilt: 5.0,
                head_dy: 2.5,
                head_tilt: 3.0,
                gaze_x: 0.0,
                gaze_y: 0.56,
                paw_lift: [5.2, 0.0],
                paw_spread: 0.34,
                tail_wag: 8.0,
                collar: Collar::FishTag,
                ..Pose::default()
            },
        },
        "knead" => {
            let mut p = sample_preview_pose(
                Behavior::Knead,
                ActionPayload::None,
                t,
                t_sec.map_or(0.8, |s| s.max(0.0) * 3.4),
                0,
                None,
            );
            p.collar = Collar::FishTag;
            p
        }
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
        "struggle" => {
            let ms = (t_sec.unwrap_or(0.30) * 1000.0).round() as u64;
            sample_preview_pose(
                Behavior::Held,
                ActionPayload::Held { struggled: true },
                0.0,
                0.0,
                5000,
                Some((MicroId::ScruffStruggle, ms)),
            )
        }
        "groom" => sample_preview_pose(
            Behavior::Groom,
            ActionPayload::Groom {
                style: GroomStyle::FacePaw,
            },
            t_sec.unwrap_or(0.50),
            0.0,
            5000,
            None,
        ),
        "groom-hind" => sample_preview_pose(
            Behavior::Groom,
            ActionPayload::Groom {
                style: GroomStyle::HindLeg,
            },
            t_sec.unwrap_or(1.0),
            0.0,
            5000,
            None,
        ),
        "yawn" => sample_preview_pose(
            Behavior::Yawn,
            ActionPayload::None,
            t_sec.unwrap_or(0.70),
            0.0,
            1400,
            None,
        ),
        "dizzy" => {
            let mut p = sample_preview_dizzy(t_sec.unwrap_or(0.95));
            p.collar = Collar::FishTag;
            p
        }
        "stretch-bow" | "sleep-loaf" | "yawn-big" | "pet-nuzzle" | "knead-bliss"
        | "watch-crouch" | "greet-blink" | "type-sleepy" | "held-long" => {
            let variant = match name {
                "stretch-bow" => PoseVariant::StretchBow,
                "sleep-loaf" => PoseVariant::SleepLoaf,
                "yawn-big" => PoseVariant::YawnBig,
                "pet-nuzzle" => PoseVariant::PetNuzzle,
                "knead-bliss" => PoseVariant::KneadBliss,
                "watch-crouch" => PoseVariant::WatchCrouch,
                "greet-blink" => PoseVariant::GreetBlink,
                "type-sleepy" => PoseVariant::TypeSleepy,
                _ => PoseVariant::HeldLong,
            };
            sample_pose_variant(
                variant,
                t_sec.unwrap_or_else(|| variant.default_preview_t()),
            )
        }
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
        "eat" | "drink" | "yarn" | "scratch" => {
            let kind = interactive_prop_kind(name).expect("已匹配互动道具");
            whisker_core::stage_prop::sample_interactive_prop(kind, t_sec.unwrap_or(0.45)).0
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
        other => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "未知姿态 {other}，可用：idle blink walk look flip squash cover peek window-peek sit lie sleep-loaf call calling stretch stretch-bow pounce drag held held-long drop chase dart watch-crouch greet-blink type type-sleepy knead knead-bliss pet-nuzzle eat drink yarn scratch panic panic-run landing landing-window collar struggle groom groom-hind yawn yawn-big dizzy depart depart-bed depart-box expr-glare expr-pout expr-curious expr-squint"
                ),
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(a: f32, b: f32, label: &str) {
        assert!((a - b).abs() < 1e-3, "{label}: {a} != {b}");
    }

    #[test]
    fn named_poses_match_core_sampler_key_fields() {
        let held = named_pose("held", None).unwrap();
        let core_held = sample_preview_pose(
            Behavior::Held,
            ActionPayload::Held { struggled: false },
            0.0,
            0.0,
            5000,
            None,
        );
        assert_close(held.dangle, core_held.dangle, "held.dangle");
        assert_close(held.body_squash, core_held.body_squash, "held.body_squash");

        let struggle = named_pose("struggle", None).unwrap();
        let core_struggle = sample_preview_pose(
            Behavior::Held,
            ActionPayload::Held { struggled: true },
            0.0,
            0.0,
            5000,
            Some((MicroId::ScruffStruggle, 300)),
        );
        assert_close(struggle.dangle, core_struggle.dangle, "struggle.dangle");
        for i in 0..4 {
            assert_close(
                struggle.leg_lift[i],
                core_struggle.leg_lift[i],
                "struggle.leg_lift",
            );
        }

        let groom = named_pose("groom", None).unwrap();
        let core_groom = sample_preview_pose(
            Behavior::Groom,
            ActionPayload::Groom {
                style: GroomStyle::FacePaw,
            },
            0.50,
            0.0,
            5000,
            None,
        );
        assert_close(groom.tongue_out, core_groom.tongue_out, "groom.tongue_out");

        let hind = named_pose("groom-hind", None).unwrap();
        let core_hind = sample_preview_pose(
            Behavior::Groom,
            ActionPayload::Groom {
                style: GroomStyle::HindLeg,
            },
            1.0,
            0.0,
            5000,
            None,
        );
        assert_close(
            hind.hind_antenna,
            core_hind.hind_antenna,
            "groom-hind.hind_antenna",
        );

        let dizzy = named_pose("dizzy", None).unwrap();
        let core_dizzy = sample_preview_dizzy(0.95);
        assert_close(dizzy.dizzy, core_dizzy.dizzy, "dizzy.dizzy");
        assert_close(
            dizzy.dizzy_phase,
            core_dizzy.dizzy_phase,
            "dizzy.dizzy_phase",
        );

        for (name, variant) in [
            ("stretch-bow", PoseVariant::StretchBow),
            ("sleep-loaf", PoseVariant::SleepLoaf),
            ("yawn-big", PoseVariant::YawnBig),
            ("pet-nuzzle", PoseVariant::PetNuzzle),
            ("knead-bliss", PoseVariant::KneadBliss),
            ("watch-crouch", PoseVariant::WatchCrouch),
            ("greet-blink", PoseVariant::GreetBlink),
            ("type-sleepy", PoseVariant::TypeSleepy),
            ("held-long", PoseVariant::HeldLong),
        ] {
            let got = named_pose(name, None).unwrap();
            let want = sample_pose_variant(variant, variant.default_preview_t());
            assert_eq!(got, want, "{name}");
        }
    }

    #[test]
    fn expression_preview_presets_have_expected_signed_channels() {
        let glare = named_pose("expr-glare", None).unwrap();
        assert!(glare.brow_press > 0.4 && glare.brow_tilt > 0.5);
        let pout = named_pose("expr-pout", None).unwrap();
        assert!(pout.brow_press > 0.1 && pout.brow_tilt < -0.5);
        let curious = named_pose("expr-curious", None).unwrap();
        assert!(curious.brow_press < -0.3);
        let squint = named_pose("expr-squint", None).unwrap();
        assert!(squint.lower_lid > 0.4 && squint.emotion == Emotion::Happy);
    }
}
