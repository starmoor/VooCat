//! 气泡档位解析、矩形命中与渲染回归测试。

use super::layout::{measure, sanitize_style};
use super::*;

#[test]
fn bubble_kind_parse_and_rect_helpers() {
    assert_eq!(BubbleKind::default(), BubbleKind::Passive);
    for (raw, want) in [
        ("passive", Some(BubbleKind::Passive)),
        ("INTERACTIVE", Some(BubbleKind::Interactive)),
        ("ack", Some(BubbleKind::AckRequired)),
        ("ack-required", Some(BubbleKind::AckRequired)),
        ("ack_required", Some(BubbleKind::AckRequired)),
        ("unknown", None),
    ] {
        assert_eq!(BubbleKind::parse(raw), want, "{raw}");
    }
    let outer = BubbleRect::new(10.0, 20.0, 100.0, 60.0);
    let inner = BubbleRect::new(26.0, 50.0, 68.0, 20.0);
    assert!(outer.contains(50.0, 55.0) && !outer.contains(110.0, 55.0));
    assert!(outer.contains_rect(inner));
    assert!(!outer.contains_rect(BubbleRect::new(0.0, 0.0, 0.0, 10.0)));
    assert_eq!(
        inner.translated(4.0, -5.0),
        BubbleRect::new(30.0, 45.0, 68.0, 20.0)
    );
}

#[test]
fn passive_matches_render_and_three_kinds_are_distinct() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let s = BubbleStyle::default();
    let rk = |t, sz, k| render_with_kind(t, &font, sz, 160.0, 1.0, &s, k).unwrap();
    let plain = render("喵~", &font, 15.0, 160.0, 1.0, &s).unwrap();
    let passive = rk("喵~", 15.0, BubbleKind::Passive);
    assert_eq!(plain, passive);
    assert!(passive.actions.is_empty());

    let inter = rk("要不要歇会儿？", 14.0, BubbleKind::Interactive);
    let p2 = render("要不要歇会儿？", &font, 14.0, 160.0, 1.0, &s).unwrap();
    assert_ne!(inter.frame.rgba, p2.frame.rgba);
    assert!(inter.width > p2.width && inter.actions.is_empty());

    let ack = rk("到点吃药啦，记得喝温水", 13.0, BubbleKind::AckRequired);
    assert_eq!(ack.actions.len(), 1);
    assert_eq!(ack.actions[0].action, BubbleAction::Ack);
    assert!(
        BubbleRect::new(0.0, 0.0, ack.width, ack.body_height).contains_rect(ack.actions[0].rect)
    );
    assert!(
        ack.height <= 86.0,
        "短提醒气泡应装进 96px 区：{}",
        ack.height
    );

    // 非有限/负样式与 NaN max_width 归一化；小数 tail_len 向上取整；超长 Ack 封顶。
    let mut bad = s;
    (bad.padding, bad.tail_len, bad.tail_half, bad.line) = (f32::NAN, -5.0, f32::INFINITY, -2.0);
    let bad_s = sanitize_style(&bad);
    let mw = measure(
        "喵",
        &font,
        13.0,
        f32::NAN,
        &bad_s,
        BubbleKind::Passive,
        None,
    );
    assert!(mw.width.is_finite() && mw.width >= 0.0 && mw.height == mw.body_height);
    let wb = render("喵", &font, 13.0, 120.0, 1.0, &bad).unwrap();
    assert_eq!(wb.height, wb.body_height);
    let mut frac = s;
    frac.tail_len = 10.3;
    let fb = render("喵", &font, 13.0, 120.0, 1.0, &frac).unwrap();
    assert_eq!(fb.frame.height, (fb.body_height + 10.3).ceil() as u32);
    let long = "记得按时吃药喝温水，".repeat(40);
    let k = BubbleKind::AckRequired;
    let cap = render_with_kind_bounded(&long, &font, 11.0, 160.0, 1.0, &s, k, Some(180.0)).unwrap();
    assert!(cap.height <= 180.0 && cap.actions[0].rect.bottom() <= cap.body_height);
}
