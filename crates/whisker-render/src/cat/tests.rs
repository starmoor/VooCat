//! 默认猫画法的单元测试。
use super::*;

#[cfg(test)]
mod cases {
    use super::*;
    use whisker_core::pose::BodyMode;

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
    }
}
