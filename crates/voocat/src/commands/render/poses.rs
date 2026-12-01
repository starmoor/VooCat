//! `voocat render --pose` 的命名姿态表与多帧条带时长约定，核心动作直接复用 `whisker_core::behavior::sample_preview_pose`。
//! 子模块导航：静态与手工编排预设姿态 `presets`、姿态表单元测试 `tests`。

use std::io;

use whisker_core::{
    behavior::{
        ActionPayload, Behavior, GroomStyle, MicroId, sample_preview_dizzy, sample_preview_pose,
    },
    pose::{BodyMode, Collar, Pose, PoseVariant, Prop, sample_pose_variant},
};

mod presets;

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
    if let Some(pose) = presets::static_pose(name, t_sec) {
        return Ok(pose);
    }
    let t = t_sec.unwrap_or(0.0).max(0.0);
    Ok(match name {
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
        "window-peek" => sample_preview_pose(
            Behavior::Peek,
            ActionPayload::None,
            t_sec.unwrap_or(0.4),
            0.0,
            4000,
            None,
        ),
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
        "eat" | "drink" | "yarn" | "scratch" => {
            let kind = interactive_prop_kind(name).expect("已匹配互动道具");
            whisker_core::stage_prop::sample_interactive_prop(kind, t_sec.unwrap_or(0.45)).0
        }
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
mod tests;
