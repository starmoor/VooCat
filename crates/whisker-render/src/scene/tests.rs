//! 整窗合成、遮挡阴影与三档气泡命中区的单元测试。

use super::*;
use crate::canvas::Canvas;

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
fn occluder_hides_body_keeps_head_and_bubble_intact() {
    let rig = RigPose::from_pose(&Pose::default());
    let occ = whisker_core::geom::Rect::new(0, 0, 112, 288);
    let font = Font::load_system().ok();
    let speech = font.as_ref().map(|_| "探头看看");
    let plain = render_rig_with_onboard_and_occluder(
        &rig,
        &Look::orange(),
        speech,
        None,
        font.as_ref(),
        1.0,
        None,
    )
    .unwrap();
    let clipped = render_rig_with_onboard_and_occluder(
        &rig,
        &Look::orange(),
        speech,
        None,
        font.as_ref(),
        1.0,
        Some(WindowOccluder {
            rect: occ,
            style: OccluderStyle::Hide,
        }),
    )
    .unwrap();
    assert!(plain.frame.is_opaque_at(85, 96 + 108));
    assert!(
        !clipped.frame.is_opaque_at(85, 96 + 108),
        "躯干应被清零透明"
    );
    assert!(clipped.frame.is_opaque_at(134, 96 + 66), "头部应保持不透明");
    let shadowed = render_rig_with_onboard_and_occluder(
        &rig,
        &Look::orange(),
        speech,
        None,
        font.as_ref(),
        1.0,
        Some(WindowOccluder {
            rect: occ,
            style: OccluderStyle::Shadow,
        }),
    )
    .unwrap();
    let body_idx = ((96 + 108) * 192 + 85) * 4;
    let head_idx = ((96 + 66) * 192 + 134) * 4;
    assert!(shadowed.frame.rgba[body_idx + 3] > 0 && shadowed.frame.rgba[body_idx + 3] < 80);
    assert!(shadowed.frame.rgba[body_idx] <= shadowed.frame.rgba[body_idx + 3]);
    assert_eq!(
        &shadowed.frame.rgba[head_idx..head_idx + 4],
        &plain.frame.rgba[head_idx..head_idx + 4],
        "阴影遮挡不应改动露出头部"
    );
    if font.is_some() {
        let top_bytes = 64 * 192 * 4;
        assert_eq!(
            plain.frame.rgba[..top_bytes],
            clipped.frame.rgba[..top_bytes],
            "气泡应在遮挡清零后合成而不被裁切"
        );
        assert_eq!(
            plain.frame.rgba[..top_bytes],
            shadowed.frame.rgba[..top_bytes],
            "气泡应在阴影遮挡后合成而不被变暗"
        );
    }

    // 显式选择 NeutralHalo 阴影样式时，遮挡区切换为中性灰+微亮轮廓，未遮挡头部保持不变。
    let occ_slice = [WindowOccluder {
        rect: occ,
        style: OccluderStyle::Shadow,
    }];
    let halo = render_rig_with_speech_and_shadow(
        &rig,
        &Look::orange(),
        None,
        None,
        None,
        1.0,
        &occ_slice,
        ShadowStyle::NeutralHalo,
    )
    .unwrap();
    assert_ne!(
        &halo.frame.rgba[body_idx..body_idx + 4],
        &shadowed.frame.rgba[body_idx..body_idx + 4]
    );
    assert_eq!(
        &halo.frame.rgba[head_idx..head_idx + 4],
        &plain.frame.rgba[head_idx..head_idx + 4]
    );
}

#[test]
fn three_bubble_kinds_report_hit_rects_inside_scene() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let rig = RigPose::from_pose(&Pose::default());
    let look = Look::orange();
    let legacy = render_rig(&rig, &look, Some("喵~"), Some(&font), 1.0).unwrap();
    let passive = render_rig_with_bubble_kind(
        &rig,
        &look,
        Some("喵~"),
        BubbleKind::Passive,
        Some(&font),
        1.0,
    )
    .unwrap();
    assert_eq!(legacy.frame.rgba, passive.frame.rgba);
    assert!(passive.bubble_rect.is_some());
    assert!(passive.bubble_actions.is_empty());

    let none = render_rig_with_bubble_kind(
        &rig,
        &look,
        Some("  "),
        BubbleKind::AckRequired,
        Some(&font),
        1.0,
    )
    .unwrap();
    assert!(none.bubble_rect.is_none() && none.bubble_actions.is_empty());

    let inter = render_rig_with_bubble_kind(
        &rig,
        &look,
        Some("聊聊吗"),
        BubbleKind::Interactive,
        Some(&font),
        1.0,
    )
    .unwrap();
    let ir = inter.bubble_rect.unwrap();
    assert!(ir.x >= 0.0 && ir.right() <= SCENE_SIZE.0 && ir.y >= 0.0 && ir.bottom() <= CAT_TOP);
    assert!(inter.bubble_actions.is_empty());

    let ack = render_rig_with_bubble_kind(
        &rig,
        &look,
        Some("到点吃药啦，记得喝温水"),
        BubbleKind::AckRequired,
        Some(&font),
        1.0,
    )
    .unwrap();
    let ar = ack.bubble_rect.unwrap();
    assert!(
        ar.x >= 0.0
            && ar.right() <= SCENE_SIZE.0
            && ar.y >= 0.0
            && ack.bubble_tail.unwrap().1 <= CAT_TOP
    );
    assert_eq!(ack.bubble_actions.len(), 1);
    assert_eq!(ack.bubble_actions[0].action, bubble::BubbleAction::Ack);
    assert!(ar.contains_rect(ack.bubble_actions[0].rect));

    // 超长提醒文案保顶并对高度封顶，按钮命中区始终完整落在气泡主体与 288px 画布内。
    let long_ack = render_rig_with_bubble_kind(
        &rig,
        &look,
        Some(&"记得按时吃药喝温水，".repeat(40)),
        BubbleKind::AckRequired,
        Some(&font),
        1.0,
    )
    .unwrap();
    let lr = long_ack.bubble_rect.unwrap();
    assert_eq!(lr.y, 0.0);
    let btn = long_ack.bubble_actions[0].rect;
    assert!(lr.contains_rect(btn) && btn.bottom() <= SCENE_SIZE.1);
}

#[test]
fn ack_bubble_with_snooze_reports_both_hit_rects_inside_scene() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let rig = RigPose::from_pose(&Pose::default());
    let look = Look::orange();

    // 未携带 snooze_label 时，render_rig_with_speech 与旧接口 100% 像素一致且仅返回 Ack 命中区。
    let single_via_kind = render_rig_with_bubble_kind(
        &rig,
        &look,
        Some("到点喝水啦"),
        BubbleKind::AckRequired,
        Some(&font),
        1.0,
    )
    .unwrap();
    let single_via_speech = render_rig_with_speech(
        &rig,
        &look,
        Some(SpeechBubble::new("到点喝水啦", BubbleKind::AckRequired)),
        None,
        Some(&font),
        1.0,
        &[],
    )
    .unwrap();
    assert_eq!(single_via_kind.frame.rgba, single_via_speech.frame.rgba);
    assert_eq!(single_via_speech.bubble_actions.len(), 1);
    assert_eq!(
        single_via_speech.bubble_actions[0].action,
        bubble::BubbleAction::Ack
    );

    // 携带 snooze_label 时，scene 同时透传 Ack 与 Snooze 两个不重叠命中区且落在画布内。
    let dual = render_rig_with_speech(
        &rig,
        &look,
        Some(SpeechBubble::new("到点喝水啦", BubbleKind::AckRequired).with_snooze("稍后10分")),
        None,
        Some(&font),
        1.0,
        &[],
    )
    .unwrap();
    assert_ne!(dual.frame.rgba, single_via_speech.frame.rgba);
    let br = dual.bubble_rect.unwrap();
    assert!(
        br.x >= 0.0 && br.right() <= SCENE_SIZE.0 && br.y >= 0.0 && br.bottom() <= SCENE_SIZE.1
    );
    assert_eq!(dual.bubble_actions.len(), 2);
    let ack = dual
        .bubble_actions
        .iter()
        .find(|hit| hit.action == bubble::BubbleAction::Ack)
        .expect("应包含 Ack 按钮");
    let snooze = dual
        .bubble_actions
        .iter()
        .find(|hit| hit.action == bubble::BubbleAction::Snooze)
        .expect("应包含 Snooze 按钮");
    assert!(br.contains_rect(ack.rect));
    assert!(br.contains_rect(snooze.rect));
    assert!(ack.rect.bottom() <= SCENE_SIZE.1 && snooze.rect.bottom() <= SCENE_SIZE.1);
    let disjoint = ack.rect.right() <= snooze.rect.x
        || snooze.rect.right() <= ack.rect.x
        || ack.rect.bottom() <= snooze.rect.y
        || snooze.rect.bottom() <= ack.rect.y;
    assert!(disjoint, "Ack 与 Snooze 命中区不应重叠");
}
