//! 默认猫画法的单元测试。
use super::*;

#[cfg(test)]
mod cases {
    use super::*;
    use whisker_core::pose::{BodyMode, Prop};

    #[test]
    fn neutral_pose_has_pixels_in_expected_places() {
        let f = render(&Pose::default(), &Look::orange(), 1.0).unwrap();
        assert_eq!((f.width, f.height), (CANVAS, CANVAS));
        for (x, y) in [(134, 66), (80, 110), (65, 148)] {
            assert!(f.is_opaque_at(x, y), "{x},{y} should be opaque");
        }
        for (x, y) in [(0, 0), (191, 0), (0, 191), (191, 191)] {
            assert!(!f.is_opaque_at(x, y), "{x},{y} should be clear");
        }
    }

    #[test]
    fn flip_mirrors_horizontally() {
        let normal = render(&Pose::default(), &Look::orange(), 1.0).unwrap();
        let flipped = render(
            &Pose {
                flip: true,
                ..Pose::default()
            },
            &Look::orange(),
            1.0,
        )
        .unwrap();
        let (l, t, r, b) = normal.opaque_bounds().unwrap();
        let (fl, ft, fr, fb) = flipped.opaque_bounds().unwrap();
        assert_eq!((b, r - l), (fb, fr - fl));
        assert_eq!(l, CANVAS as i32 - 1 - fr);
        assert_eq!(t, ft);
    }

    #[test]
    fn flipped_ears_head_tilt_and_cover_paws_mirror_without_detaching() {
        let samples = [
            Pose {
                mode: BodyMode::Sit,
                ear_l: -10.0,
                ear_r: 19.0,
                head_dx: 2.5,
                head_dy: 1.5,
                ..Pose::default()
            },
            Pose {
                dangle: 1.0,
                ear_l: -18.0,
                ear_r: -18.0,
                head_tilt: 8.5,
                ..Pose::default()
            },
            Pose {
                mode: BodyMode::Lie,
                ear_l: -26.0,
                ear_r: -26.0,
                head_tilt: 2.0,
                ..Pose::default()
            },
            Pose {
                mode: BodyMode::Sit,
                cover_eyes: 1.0,
                head_tilt: -10.0,
                ear_l: -12.0,
                ear_r: 12.0,
                ..Pose::default()
            },
        ];
        for pose in samples {
            let normal = render(&pose, &Look::orange(), 1.0).unwrap();
            let flipped = render(&Pose { flip: true, ..pose }, &Look::orange(), 1.0).unwrap();
            let (l, t, r, b) = normal.opaque_bounds().unwrap();
            let (fl, ft, fr, fb) = flipped.opaque_bounds().unwrap();
            assert!((t - ft).abs() <= 1, "pose={pose:?}: t={t}, ft={ft}");
            assert!((b - fb).abs() <= 1, "pose={pose:?}: b={b}, fb={fb}");
            assert!(
                (l - (CANVAS as i32 - 1 - fr)).abs() <= 1,
                "pose={pose:?}: l={l}, fr={fr}"
            );
            assert!(
                (r - (CANVAS as i32 - 1 - fl)).abs() <= 1,
                "pose={pose:?}: r={r}, fl={fl}"
            );
        }
    }

    #[test]
    fn closed_eyes_and_gaze_still_render() {
        let p = Pose {
            eye_open: 0.0,
            gaze_x: 1.0,
            gaze_y: -1.0,
            flip: true,
            ..Pose::default()
        };
        let f = render(&p, &Look::orange(), 2.0).unwrap();
        assert_eq!((f.width, f.height), (CANVAS * 2, CANVAS * 2));
        // 朝左时镜子在 192-134-1=57 那一侧，眼白位置换成闭眼的弧线，头仍然在那里。
        assert!(f.is_opaque_at(57 * 2 + 1, 60 * 2));
    }

    #[test]
    fn sit_and_lie_keep_feet_on_ground() {
        for mode in [BodyMode::Sit, BodyMode::Lie] {
            let f = render(
                &Pose {
                    mode,
                    ..Pose::default()
                },
                &Look::orange(),
                1.0,
            )
            .unwrap();
            let (_, _, _, bottom) = f.opaque_bounds().unwrap();
            // 描边压在 150 的脚底线上，各向外伸一半线宽。
            assert!((150..=155).contains(&bottom), "{mode:?} bottom {bottom}");
            // 头部中心附近有毛。
            let (hx, hy) = mode.head_center();
            assert!(f.is_opaque_at(hx as i32, hy as i32));
        }
    }

    /// 某种颜色的像素在整帧里的重心横坐标，找不到返回 None。
    fn centroid_x(f: &Frame, rgba: [u8; 4]) -> Option<f32> {
        let pixels = f.width as u64 * f.height as u64;
        let mut sum = 0u64;
        let mut n = 0u64;
        for i in 0..pixels {
            if f.rgba[i as usize * 4..i as usize * 4 + 4] == rgba {
                sum += i % f.width as u64;
                n += 1;
            }
        }
        (n > 0).then(|| sum as f32 / n as f32)
    }

    #[test]
    fn pupils_look_toward_the_cursor_even_when_flipped() {
        for flip in [false, true] {
            // 瞳孔重心相对眼白重心偏右，才算看向屏幕右方。
            let offset = |gaze: f32| {
                let f = render(
                    &Pose {
                        gaze_x: gaze,
                        flip,
                        ..Pose::default()
                    },
                    &Look::orange(),
                    1.0,
                )
                .unwrap();
                let pupil = centroid_x(&f, PUPIL_RGBA).unwrap();
                let white = centroid_x(&f, [255, 255, 255, 255]).unwrap();
                pupil - white
            };
            let (right, left) = (offset(1.0), offset(-1.0));
            assert!(right > left + 4.0, "flip={flip}: 看右 {right}，看左 {left}");
        }
    }

    #[test]
    fn pupil_stays_pure_black_even_with_golden_iris() {
        let mut look = Look::orange();
        look.eye = rgb(0xF6_C9_3B); // 金黄色虹膜
        let f = render(&Pose::default(), &look, 1.0).unwrap();
        assert!(
            centroid_x(&f, PUPIL_RGBA).is_some(),
            "金黄色虹膜下瞳孔仍必须是纯黑色"
        );
        assert!(
            centroid_x(&f, [0xF6, 0xC9, 0x3B, 255]).is_some(),
            "虹膜色环应保留"
        );
    }

    #[test]
    fn bad_scale_falls_back_to_one() {
        assert!(render(&Pose::default(), &Look::orange(), 0.0).is_some());
    }

    #[test]
    fn non_finite_pose_still_draws_a_cat() {
        // NaN 过不了 clamp，路径里带 NaN 就拼不出来。哪一项坏掉都不该让整只猫消失。
        let mut bad = Pose {
            body_squash: f32::NAN,
            gaze_x: f32::NAN,
            head_dx: f32::NAN,
            head_tilt: f32::NEG_INFINITY,
            body_dy: f32::INFINITY,
            tail_lift: f32::NAN,
            tail_wag: f32::NAN,
            ear_l: f32::NAN,
            leg_dx: [f32::NAN; 4],
            leg_lift: [f32::NAN; 4],
            paw_lift: [f32::NAN; 2],
            eye_open: f32::NAN,
            blush: f32::NAN,
            ..Pose::default()
        };
        for mode in [BodyMode::Stand, BodyMode::Sit, BodyMode::Lie] {
            bad.mode = mode;
            bad.prop = Prop::Nest;
            let f = render(&bad, &Look::orange(), 1.0).expect("猫应该还画得出来");
            assert!(f.is_opaque_at(134, 66), "{mode:?} 头不见了");
            assert!(f.is_opaque_at(80, 110), "{mode:?} 身体不见了");
        }

        let bad_rig = RigPose {
            facing_scale: 0.0,
            head_yaw: f32::NAN,
            tail_yaw: f32::INFINITY,
            gaze_screen_x: f32::NEG_INFINITY,
            ..RigPose::default()
        };
        let f =
            render_rig(&bad_rig, &Look::orange(), 1.0).expect("转身 NaN 字段不应导致整只猫消失");
        let (l, _, r, _) = f.opaque_bounds().unwrap();
        assert!(r - l >= 40, "转身 NaN 兜底帧宽度过窄: {}", r - l);
    }

    fn opaque_centroid_x(f: &Frame) -> f32 {
        let mut sum = 0u64;
        let mut n = 0u64;
        for y in 0..f.height {
            for x in 0..f.width {
                if f.is_opaque_at(x as i32, y as i32) {
                    sum += x as u64;
                    n += 1;
                }
            }
        }
        assert!(n > 0, "渲染帧不应全透明");
        sum as f32 / n as f32
    }

    #[test]
    fn staggered_turn_is_continuous_without_sliver_collapse_or_snap() {
        let look = Look::orange();
        for mode in [BodyMode::Stand, BodyMode::Sit, BodyMode::Lie] {
            let base_pose = Pose {
                mode,
                collar: Collar::Bell,
                ..Pose::default()
            };
            // 同步扫过与头->躯干->尾错峰扫过（含两端稳态 ±1.0）
            for staggered in [false, true] {
                let steps = 40usize;
                let mut prev_cx: Option<f32> = None;
                let mut max_jump = 0.0f32;
                for s in 0..=steps {
                    let t = s as f32 / steps as f32;
                    let yaw = 1.0 - 2.0 * t;
                    let (head_yaw, body_yaw, tail_yaw) = if staggered {
                        let ease = |p: f32| {
                            let c = p.clamp(0.0, 1.0);
                            1.0 - 2.0 * (c * c * (3.0 - 2.0 * c))
                        };
                        (ease(t * 1.45), ease(t * 1.15 - 0.05), ease(t * 1.15 - 0.15))
                    } else {
                        (yaw, yaw, yaw)
                    };
                    let mut rig = RigPose::from_pose(&Pose {
                        flip: s == steps,
                        ..base_pose
                    });
                    if s > 0 && s < steps {
                        rig.facing_scale = body_yaw;
                        rig.head_yaw = head_yaw;
                        rig.tail_yaw = tail_yaw;
                        rig.flip = body_yaw < 0.0;
                    }
                    let f = render_rig(&rig, &look, 1.0).expect("转身每一帧都应能正常绘制");
                    let (l, t_b, r, b) = f.opaque_bounds().unwrap();
                    let w = r - l + 1;
                    let h = b - t_b + 1;
                    assert!(
                        w >= 55 && h >= 55,
                        "{mode:?} staggered={staggered} step={s}: 轮廓压扁成纸片 ({w}x{h})"
                    );
                    let (hx, hy) = rig.head_in_canvas();
                    assert!(
                        f.is_opaque_at(hx.round() as i32, hy.round() as i32),
                        "{mode:?} staggered={staggered} step={s}: 头部锚点 ({hx:.1},{hy:.1}) 脱节"
                    );
                    let cx = opaque_centroid_x(&f);
                    if let Some(prev) = prev_cx {
                        max_jump = max_jump.max((cx - prev).abs());
                    }
                    prev_cx = Some(cx);
                }
                assert!(
                    max_jump <= 4.5,
                    "{mode:?} staggered={staggered}: 相邻帧重心 X 最大跳变过大 ({max_jump:.2}px)"
                );
            }
        }
    }

    #[test]
    fn turning_gaze_stays_locked_in_screen_space_across_zero() {
        let look = Look::orange();
        for yaw in [0.4f32, 0.05, -0.05, -0.4] {
            let mut rig = RigPose::from_pose(&Pose {
                mode: BodyMode::Sit,
                gaze_x: 1.0,
                ..Pose::default()
            });
            rig.facing_scale = yaw;
            rig.head_yaw = yaw;
            rig.tail_yaw = yaw;
            rig.flip = yaw < 0.0;
            rig.gaze_x = if yaw < 0.0 { -1.0 } else { 1.0 };
            rig.gaze_screen_x = 1.0;
            let f_right = render_rig(&rig, &look, 1.0).unwrap();
            let off_right = centroid_x(&f_right, PUPIL_RGBA).unwrap()
                - centroid_x(&f_right, [255, 255, 255, 255]).unwrap();

            rig.gaze_x = -rig.gaze_x;
            rig.gaze_screen_x = -1.0;
            let f_left = render_rig(&rig, &look, 1.0).unwrap();
            let off_left = centroid_x(&f_left, PUPIL_RGBA).unwrap()
                - centroid_x(&f_left, [255, 255, 255, 255]).unwrap();

            assert!(
                off_right > off_left + 4.0,
                "yaw={yaw}: 跨零转身时瞳孔应持续朝屏幕目标侧看 (right={off_right:.2}, left={off_left:.2})"
            );
        }
    }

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
            let mut sample =
                sample_preview_pose(beh, payload.clone(), t_sec, t_sec * 4.0, dur, None);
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
}
