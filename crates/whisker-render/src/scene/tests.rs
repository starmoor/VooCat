//! 整窗合成与遮挡阴影的单元测试。
//! 子模块导航：三档气泡与确认/延后双按钮命中区测试见 `scene/tests/bubble.rs`；遮挡与气泡合成顺序测试见 `scene/tests/occluder.rs`。

use super::*;
use crate::canvas::Canvas;

mod bubble;
mod occluder;

fn bottom_of(pose: &Pose) -> i32 {
    let mut cv = Canvas::new(192, 288, 1.0).unwrap();
    cat::draw_at(&mut cv, pose, &Look::orange(), (0.0, CAT_TOP)).unwrap();
    cv.into_frame().opaque_bounds().unwrap().3
}

#[test]
fn pivots_follow_the_cat_into_the_scene() {
    let plain = bottom_of(&Pose::default());
    // 压扁绕脚底算：猫画在窗口下半截时脚也要钉在原地，不能绕 150 那条线缩。
    // 脚底是抗锯齿的描边，压扁后落在半像素上会差一行。
    let squashed = bottom_of(&Pose {
        body_squash: 0.7,
        ..Pose::default()
    });
    assert!((plain - squashed).abs() <= 1, "脚底 {plain} 对 {squashed}");
    // 歪头绕脖子算：头只该在脖子上转一转，不该整颗横着甩出去。
    let centroid = |tilt: f32| -> f32 {
        let mut cv = Canvas::new(192, 288, 1.0).unwrap();
        cat::draw_at(
            &mut cv,
            &Pose {
                head_tilt: tilt,
                ..Pose::default()
            },
            &Look::orange(),
            (0.0, CAT_TOP),
        )
        .unwrap();
        let f = cv.into_frame();
        let mut sum = 0u64;
        let mut n = 0u64;
        for i in 0..f.rgba.len() / 4 {
            // 纯黑瞳孔只在头上有，拿它当头的位置。
            if f.rgba[i * 4..i * 4 + 4] == [0x16, 0x12, 0x12, 255] {
                sum += (i % f.width as usize) as u64;
                n += 1;
            }
        }
        assert!(n > 0);
        sum as f32 / n as f32
    };
    let shift = (centroid(10.0) - centroid(0.0)).abs();
    assert!(shift < 6.0, "歪头把纹挪了 {shift}");
}

#[test]
fn bubble_stays_inside_the_scene() {
    // 测试环境不一定有中文字体，没有就只验证不 panic 的路径。
    let Ok(font) = Font::load_system() else {
        return;
    };
    let cases: [(&str, bool); 5] = [
        ("", false),
        ("   \n  ", false),
        ("喵", true),
        (&"很长".repeat(80), true),
        (&"word ".repeat(60), true),
    ];
    for (text, visible) in cases {
        for flip in [false, true] {
            let scene = super::render(
                &Pose {
                    flip,
                    ..Pose::default()
                },
                &Look::orange(),
                Some(text),
                Some(&font),
                1.0,
            )
            .unwrap();
            assert_eq!((scene.frame.width, scene.frame.height), (192, 288));
            // 气泡区是上面 96 行，猫在下面。空话不出气泡，有话一定有像素。
            let bubble_pixels = (0..96 * 192)
                .filter(|i| scene.frame.rgba[i * 4 + 3] != 0)
                .count();
            assert_eq!(bubble_pixels > 0, visible, "{text:?} flip={flip}");
            let head_x = if flip { 191 - 134 } else { 134 };
            assert!(scene.frame.is_opaque_at(head_x, 96 + 66));
            if visible {
                let tail = scene.bubble_tail.unwrap();
                assert!((0.0..=192.0).contains(&tail.0));
                // 一两行的话尾巴指着猫耳朵上方；话太长时气泡贴着窗口顶往下长，尾巴会压到猫身上。
                let short = text.chars().count() <= 28;
                assert_eq!(tail.1 <= CAT_TOP, short, "{text:?} flip={flip}");
            }
        }
    }
}

#[test]
fn tall_bubble_keeps_its_top_inside_the_window() {
    // 排得下就与猫耳朵留缝，排不下就贴着窗口顶，不能让第一行被窗口边裁掉。
    assert_eq!(bubble_top(52.0), 40.0);
    assert_eq!(bubble_top(86.0), BUBBLE_MARGIN);
    assert_eq!(bubble_top(120.0), 0.0);
}

#[test]
fn onboard_props_render_distinct_frames_for_package_tag_and_call() {
    use whisker_core::onboard::{CallVisual, PackageVisual, TagVisual};
    let look = Look::orange();
    let pose = Pose::default();
    let plain = render(&pose, &look, None, None, 1.0).unwrap();
    let pkg = render_with_onboard(
        &pose,
        &look,
        None,
        Some(&OnboardVisual {
            show_cat: false,
            package: Some(PackageVisual {
                lift: 0.0,
                squash: 1.0,
                tilt: 0.0,
                open: 0.0,
                dust: 0.5,
                offset_x: 0.0,
                show_label: true,
                note: Some("橘猫\n1岁".to_string()),
                in_front_of_cat: true,
            }),
            tag: None,
            call: None,
        }),
        None,
        1.0,
    )
    .unwrap();
    assert!(pkg.frame.opaque_bounds().is_some());
    assert_ne!(pkg.frame.rgba, plain.frame.rgba);

    let tag = render_with_onboard(
        &pose,
        &look,
        None,
        Some(&OnboardVisual {
            show_cat: true,
            package: None,
            tag: Some(TagVisual {
                name: "团子".into(),
                engrave: 1.0,
                tilt: 0.0,
                erase: 1.0,
                dimmed: false,
                caret_on: false,
            }),
            call: None,
        }),
        None,
        1.0,
    )
    .unwrap();
    assert_ne!(tag.frame.rgba, plain.frame.rgba);

    let call = render_with_onboard(
        &pose,
        &look,
        None,
        Some(&OnboardVisual {
            show_cat: true,
            package: None,
            tag: None,
            call: Some(CallVisual {
                phase: 0.3,
                signal: 1.0,
                calling: false,
            }),
        }),
        None,
        1.0,
    )
    .unwrap();
    assert_ne!(call.frame.rgba, plain.frame.rgba);
}

#[test]
fn yarn_overlay_renders_in_safe_zone_and_guards_offscreen_or_nan() {
    let rig = RigPose::from_pose(&Pose::default());
    let look = Look::orange();
    let plain = render_rig_with_scene_overlays(
        &rig,
        &look,
        None,
        None,
        None,
        1.0,
        &[],
        ShadowStyle::Dark,
        None,
        None,
        None,
        None,
    )
    .unwrap();

    // 有效前景滚动毛线球应产生可见叠加像素，且不侵入上方气泡区
    let with_yarn = render_rig_with_scene_overlays(
        &rig,
        &look,
        None,
        None,
        None,
        1.0,
        &[],
        ShadowStyle::Dark,
        None,
        None,
        None,
        Some(YarnOverlay {
            style: stage_prop::RollingYarnStyle::new((142.0, CAT_TOP + 136.0), 1.2)
                .with_velocity(0.75)
                .with_bounce(0.4, 0.0),
        }),
    )
    .unwrap();
    assert_ne!(with_yarn.frame.rgba, plain.frame.rgba);

    // 越界（上方气泡区）或 NaN 坐标应被安全跳过，与默认路径零差异
    for invalid in [
        stage_prop::RollingYarnStyle::new((96.0, 12.0), 0.5),
        stage_prop::RollingYarnStyle::new((f32::NAN, CAT_TOP + 130.0), 0.5),
        stage_prop::RollingYarnStyle::new((999.0, CAT_TOP + 130.0), 0.5),
    ] {
        let guarded = render_rig_with_scene_overlays(
            &rig,
            &look,
            None,
            None,
            None,
            1.0,
            &[],
            ShadowStyle::Dark,
            None,
            None,
            None,
            Some(YarnOverlay { style: invalid }),
        )
        .unwrap();
        assert_eq!(guarded.frame.rgba, plain.frame.rgba);
    }
}

#[test]
fn weather_overlay_renders_in_cat_safe_zone_and_none_matches_plain() {
    let rig = RigPose::from_pose(&Pose::default());
    let look = Look::orange();
    let plain = render_rig_with_scene_overlays(
        &rig,
        &look,
        None,
        None,
        None,
        1.0,
        &[],
        ShadowStyle::Dark,
        None,
        None,
        None,
        None,
    )
    .unwrap();
    let none_weather = render_rig_with_weather_and_overlays(
        &rig,
        &look,
        None,
        None,
        None,
        1.0,
        &[],
        ShadowStyle::Dark,
        None,
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(none_weather.frame.rgba, plain.frame.rgba);

    let rainy = render_rig_with_weather_and_overlays(
        &rig,
        &look,
        None,
        None,
        None,
        1.0,
        &[],
        ShadowStyle::Dark,
        None,
        None,
        None,
        None,
        Some(WeatherOverlay {
            style: cat::WeatherFxStyle::new(cat::WeatherFxKind::Rain, 0.35),
        }),
    )
    .unwrap();
    assert_ne!(rainy.frame.rgba, plain.frame.rgba);
    // 气泡区（y < 96）不应被微天气像素侵入
    let bubble_pixels = (0..96 * 192)
        .filter(|i| rainy.frame.rgba[i * 4 + 3] != 0)
        .count();
    assert_eq!(bubble_pixels, 0);
}
