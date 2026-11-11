//! 连续眉眼通道（`brow_press` / `brow_tilt` / `lower_lid`）渲染与零回归测试。

use super::*;

fn diff_pixel_count(a: &Frame, b: &Frame) -> usize {
    assert_eq!((a.width, a.height), (b.width, b.height));
    a.rgba
        .chunks_exact(4)
        .zip(b.rgba.chunks_exact(4))
        .filter(|(pa, pb)| pa != pb)
        .count()
}

fn has_edge_clipping(frame: &Frame) -> bool {
    let w = frame.width as usize;
    let h = frame.height as usize;
    let alpha = |x: usize, y: usize| frame.rgba[(y * w + x) * 4 + 3];
    (0..w).any(|x| alpha(x, 0) > 0 || alpha(x, h - 1) > 0)
        || (0..h).any(|y| alpha(0, y) > 0 || alpha(w - 1, y) > 0)
}

#[test]
fn neutral_expression_is_byte_identical_to_default_pose() {
    let look = Look::orange();
    let baseline = render(&Pose::default(), &look, 1.0).expect("baseline frame");
    let explicit_zero = render(
        &Pose {
            brow_press: 0.0,
            brow_tilt: 0.0,
            lower_lid: 0.0,
            ..Pose::default()
        },
        &look,
        1.0,
    )
    .expect("explicit zero frame");
    assert_eq!(baseline.rgba, explicit_zero.rgba);
    assert!(!has_edge_clipping(&baseline));
}

#[test]
fn four_expression_presets_render_unclipped_and_distinct_from_default() {
    let look = Look::orange();
    let base = render(&Pose::default(), &look, 1.0).expect("base");

    let angry = Pose {
        brow_press: 0.65,
        brow_tilt: 0.75,
        ..Pose::default()
    };
    let worried = Pose {
        brow_press: 0.35,
        brow_tilt: -0.8,
        ..Pose::default()
    };
    let curious = Pose {
        brow_press: -0.6,
        ..Pose::default()
    };
    let happy_squint = Pose {
        emotion: Emotion::Happy,
        lower_lid: 0.65,
        ..Pose::default()
    };
    let half_lidded = Pose {
        brow_press: 0.55,
        lower_lid: 0.5,
        ..Pose::default()
    };

    let frames: Vec<(&str, Frame)> = [
        ("angry", angry),
        ("worried", worried),
        ("curious", curious),
        ("happy_squint", happy_squint),
        ("half_lidded", half_lidded),
    ]
    .into_iter()
    .map(|(name, pose)| {
        let f = render(&pose, &look, 1.0).expect(name);
        assert!(!has_edge_clipping(&f), "{name} 不应裁切画布边缘");
        let diff = diff_pixel_count(&base, &f);
        assert!(
            diff >= 80,
            "{name} 应与默认中性脸有明显像素差异，实测 diff={diff}"
        );
        (name, f)
    })
    .collect();

    // 任意两种不同表情之间也应肉眼可辨。
    for i in 0..frames.len() {
        for j in (i + 1)..frames.len() {
            let d = diff_pixel_count(&frames[i].1, &frames[j].1);
            assert!(
                d >= 60,
                "{} 与 {} 表情应可明显区分，实测 diff={d}",
                frames[i].0,
                frames[j].0
            );
        }
    }
}

#[test]
fn expression_renders_cleanly_when_flipped_or_given_non_finite_rig() {
    let look = Look::orange();
    let flipped_base = render(
        &Pose {
            flip: true,
            ..Pose::default()
        },
        &look,
        1.0,
    )
    .expect("flipped base");
    let flipped_angry = render(
        &Pose {
            flip: true,
            brow_press: 0.65,
            brow_tilt: 0.75,
            lower_lid: 0.35,
            ..Pose::default()
        },
        &look,
        1.0,
    )
    .expect("flipped angry");
    assert!(!has_edge_clipping(&flipped_angry));
    assert!(diff_pixel_count(&flipped_base, &flipped_angry) >= 80);

    // 传入非有限值 RigPose 经 finite_rig 兜底后应与中性基准一致且不崩溃。
    let mut bad_rig = RigPose::from_pose(&Pose::default());
    bad_rig.brow_press = f32::NAN;
    bad_rig.brow_tilt = f32::INFINITY;
    bad_rig.lower_lid = f32::NEG_INFINITY;
    let recovered = render_rig(&bad_rig, &look, 1.0).expect("recovered frame");
    let base = render(&Pose::default(), &look, 1.0).expect("base");
    assert_eq!(recovered.rgba, base.rgba);
}
