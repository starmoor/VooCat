//! 默认猫晕眩特效、坐姿动作、惊吓剪影、退场主题与互动道具边界单元测试。

use crate::cat::*;
use whisker_core::pose::BodyMode;

#[test]
fn dizzy_renders_distinct_unclipped_pixels_and_survives_nan() {
    let look = Look::orange();
    let plain = render(
        &Pose {
            mode: BodyMode::Sit,
            ..Pose::default()
        },
        &look,
        1.0,
    )
    .unwrap();
    let dizzy = whisker_core::behavior::sample_preview_dizzy(0.95);
    for t_sec in [0.45f32, 0.95, 1.45, 1.85] {
        let sample = whisker_core::behavior::sample_preview_dizzy(t_sec);
        for flip in [false, true] {
            let f = render(&Pose { flip, ..sample }, &look, 1.0).unwrap();
            let (l, t, r, _) = f.opaque_bounds().unwrap();
            assert!(
                l > 0 && t > 0 && r < CANVAS as i32 - 1,
                "t={t_sec}, flip={flip}: 晕眩星环不应在 192×192 边缘裁切 (l={l}, t={t}, r={r})"
            );
        }
    }
    let f_mid = render(&dizzy, &look, 1.0).unwrap();
    assert_ne!(
        f_mid.rgba, plain.rgba,
        "晕眩态应渲染出可见的漩涡眼与星环差异"
    );
    let bad = Pose {
        dizzy: f32::NAN,
        dizzy_phase: f32::INFINITY,
        mouth_open: f32::NAN,
        ..Pose::default()
    };
    assert!(render(&bad, &look, 1.0).is_some());
}

#[test]
fn sit_poses_stay_unclipped_and_mouth_open_renders_distinct_pixels() {
    use whisker_core::behavior::{ActionPayload, Behavior, GroomStyle, sample_preview_pose};
    let look = Look::orange();
    let cases: &[(&str, Behavior, ActionPayload, f32, u64)] = &[
        ("sit", Behavior::Idle, ActionPayload::None, 0.0, 0),
        ("watch", Behavior::Watch, ActionPayload::None, 0.50, 0),
        (
            "yawn-early",
            Behavior::Yawn,
            ActionPayload::None,
            0.20,
            1400,
        ),
        ("yawn-open", Behavior::Yawn, ActionPayload::None, 0.30, 1400),
        ("yawn-peak", Behavior::Yawn, ActionPayload::None, 0.70, 1400),
        (
            "yawn-close",
            Behavior::Yawn,
            ActionPayload::None,
            1.05,
            1400,
        ),
        (
            "groom-face",
            Behavior::Groom,
            ActionPayload::Groom {
                style: GroomStyle::FacePaw,
            },
            0.70,
            5000,
        ),
        (
            "groom-hind",
            Behavior::Groom,
            ActionPayload::Groom {
                style: GroomStyle::HindLeg,
            },
            1.0,
            5000,
        ),
        ("type", Behavior::Type, ActionPayload::None, 0.45, 0),
        ("knead", Behavior::Knead, ActionPayload::None, 0.80, 0),
    ];
    for &(name, beh, ref payload, t_sec, dur) in cases {
        let mut sample = sample_preview_pose(beh, payload.clone(), t_sec, t_sec * 4.0, dur, None);
        sample.mode = BodyMode::Sit;
        for flip in [false, true] {
            let f = render(&Pose { flip, ..sample }, &look, 1.0).unwrap();
            let (l, t, r, b) = f.opaque_bounds().unwrap();
            assert!(
                l > 0 && t > 0 && r < CANVAS as i32 - 1 && b < CANVAS as i32 - 1,
                "{name} flip={flip}: 坐姿不应在 192×192 边缘裁切 (l={l}, t={t}, r={r}, b={b})"
            );
        }
    }
    for (beh, payload, micro, ms) in [
        (
            Behavior::Idle,
            ActionPayload::None,
            whisker_core::behavior::MicroId::LedgeDangle,
            840,
        ),
        (
            Behavior::Groom,
            ActionPayload::Groom {
                style: GroomStyle::HindLeg,
            },
            whisker_core::behavior::MicroId::GroomPause,
            350,
        ),
    ] {
        let mut sample = sample_preview_pose(beh, payload, 1.0, 4.0, 5000, Some((micro, ms)));
        sample.mode = BodyMode::Sit;
        for flip in [false, true] {
            let f = render(&Pose { flip, ..sample }, &look, 1.0).unwrap();
            let (l, t, r, b) = f.opaque_bounds().unwrap();
            assert!(
                l > 0 && t > 0 && r < CANVAS as i32 - 1 && b < CANVAS as i32 - 1,
                "{micro:?} flip={flip}: 坐姿微动作不应裁切 (l={l}, t={t}, r={r}, b={b})"
            );
        }
    }
    let closed = Pose {
        mode: BodyMode::Sit,
        ..Pose::default()
    };
    let open = Pose {
        mouth_open: 1.0,
        ..closed
    };
    assert_ne!(
        render(&closed, &look, 1.0).unwrap().rgba,
        render(&open, &look, 1.0).unwrap().rgba
    );
}

#[test]
fn panic_silhouette_renders_unclipped_and_distinct_from_stand() {
    let look = Look::orange();
    let panic = Pose {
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
    };
    let stand = render(&Pose::default(), &look, 1.0).unwrap();
    for flip in [false, true] {
        let f = render(&Pose { flip, ..panic }, &look, 1.0).unwrap();
        let (l, t, r, b) = f.opaque_bounds().unwrap();
        assert!(
            l > 0 && t > 0 && r < CANVAS as i32 - 1 && b < CANVAS as i32 - 1,
            "panic flip={flip}: 高拱背惊吓剪影不应在 192×192 裁切 (l={l}, t={t}, r={r}, b={b})"
        );
        if !flip {
            assert_ne!(f.rgba, stand.rgba, "惊吓剪影应与普通站姿明显不同");
        }
    }
}

#[test]
fn depart_themes_render_unclipped_and_distinct() {
    use whisker_core::depart::{DepartState, DepartTheme};
    let look = Look::orange();
    let themes = [
        DepartTheme::Door,
        DepartTheme::CatBed,
        DepartTheme::CardboardBox,
    ];
    let sample_rig = |ms: u64, flip: bool, theme: DepartTheme| {
        let d = DepartState::at_ms_with_theme(ms, flip, theme);
        let mut rig = RigPose::from_pose(&d.pose(&Pose::default()));
        rig.stage_prop = Some(d.stage_prop());
        rig
    };
    for theme in themes {
        for ms in [120u64, 320, 650, 1060, 1220] {
            for flip in [false, true] {
                let rig = sample_rig(ms, flip, theme);
                let f = render_rig(&rig, &look, 1.0).unwrap();
                let (l, t, r, b) = f.opaque_bounds().unwrap();
                assert!(
                    l > 0 && t > 0 && r < CANVAS as i32 - 1 && b < CANVAS as i32 - 1,
                    "{theme:?} ms={ms} flip={flip}: 退场画面不应在 192×192 边缘裁切 (l={l}, t={t}, r={r}, b={b})"
                );
            }
        }
    }
    let samples: Vec<_> = themes
        .iter()
        .map(|&theme| {
            let rig = sample_rig(650, false, theme);
            render_rig(&rig, &look, 1.0).unwrap().rgba
        })
        .collect();
    assert_ne!(samples[0], samples[1], "小木门与猫窝退场应渲染出不同画面");
    assert_ne!(samples[0], samples[2], "小木门与纸箱退场应渲染出不同画面");
    assert_ne!(samples[1], samples[2], "猫窝与纸箱退场应渲染出不同画面");
}

#[test]
fn interactive_props_render_unclipped_and_distinct() {
    use whisker_core::stage_prop::{PropKind, StageProp, sample_interactive_prop};
    let look = Look::orange();
    let kinds = [
        PropKind::FoodBowl,
        PropKind::WaterBowl,
        PropKind::YarnBall,
        PropKind::ScratchPost,
    ];
    let mut mid_frames = Vec::with_capacity(kinds.len());
    for kind in kinds {
        for t_sec in [0.15f32, 0.55, 0.95] {
            for flip in [false, true] {
                let (mut pose, param) = sample_interactive_prop(kind, t_sec);
                pose.flip = flip;
                let mut rig = RigPose::from_pose(&pose);
                rig.stage_prop = Some(StageProp::active(kind, param));
                let f = render_rig(&rig, &look, 1.0).unwrap();
                let (l, t, r, b) = f.opaque_bounds().unwrap();
                assert!(
                    l > 0 && t > 0 && r < CANVAS as i32 - 1 && b < CANVAS as i32 - 1,
                    "{kind:?} t={t_sec} flip={flip}: 互动道具不应在 192×192 边缘裁切 (l={l}, t={t}, r={r}, b={b})"
                );
                if !flip && (t_sec - 0.55).abs() < 1e-3 {
                    mid_frames.push(f.rgba);
                }
            }
        }
    }
    for i in 0..mid_frames.len() {
        for j in (i + 1)..mid_frames.len() {
            assert_ne!(
                mid_frames[i], mid_frames[j],
                "互动道具 {:?} 与 {:?} 应渲染出明显不同画面",
                kinds[i], kinds[j]
            );
        }
    }
}
