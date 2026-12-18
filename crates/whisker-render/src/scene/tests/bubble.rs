//! 整窗场景下三档气泡与确认/延后双按钮命中区的单元测试。

use super::*;
use crate::bubble::BubbleAction;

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
    assert_eq!(ack.bubble_actions[0].action, BubbleAction::Ack);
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
        BubbleAction::Ack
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
        .find(|hit| hit.action == BubbleAction::Ack)
        .expect("应包含 Ack 按钮");
    let snooze = dual
        .bubble_actions
        .iter()
        .find(|hit| hit.action == BubbleAction::Snooze)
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
