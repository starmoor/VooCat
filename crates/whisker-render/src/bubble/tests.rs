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
    assert!(outer.intersects(inner));
    assert!(!inner.intersects(BubbleRect::new(94.0, 50.0, 40.0, 20.0)));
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

#[test]
fn ack_required_dual_buttons_layout_and_hit_testing() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let s = BubbleStyle::default();
    let text = "到点吃药啦，记得喝温水";

    // 未提供 snooze_label（或仅空白）时，render_speech 与 render_with_kind 完全像素一致。
    let single =
        render_with_kind(text, &font, 13.0, 160.0, 1.0, &s, BubbleKind::AckRequired).unwrap();
    let via_speech_none = render_speech(
        SpeechBubble::new(text, BubbleKind::AckRequired),
        &font,
        13.0,
        160.0,
        1.0,
        &s,
    )
    .unwrap();
    let via_speech_blank = render_speech(
        SpeechBubble::new(text, BubbleKind::AckRequired).with_snooze("   "),
        &font,
        13.0,
        160.0,
        1.0,
        &s,
    )
    .unwrap();
    assert_eq!(single, via_speech_none);
    assert_eq!(single, via_speech_blank);

    // Passive / Interactive 即使附带 snooze_label 也忽略，不渲染按钮。
    let passive_ignored = render_speech(
        SpeechBubble::new(text, BubbleKind::Passive).with_snooze("稍后10分"),
        &font,
        13.0,
        160.0,
        1.0,
        &s,
    )
    .unwrap();
    assert!(passive_ignored.actions.is_empty());

    // AckRequired + "稍后10分" 返回独立互不重叠的 Ack / Snooze 双命中区，且都在气泡与画布内。
    let dual = render_speech(
        SpeechBubble::new(text, BubbleKind::AckRequired).with_snooze("稍后10分"),
        &font,
        13.0,
        160.0,
        1.0,
        &s,
    )
    .unwrap();
    assert_ne!(dual.frame.rgba, single.frame.rgba);
    assert_eq!(dual.actions.len(), 2);
    assert_eq!(dual.actions[0].action, BubbleAction::Ack);
    assert_eq!(dual.actions[1].action, BubbleAction::Snooze);

    let ack_r = dual.actions[0].rect;
    let snz_r = dual.actions[1].rect;
    let body_bounds = BubbleRect::new(0.0, 0.0, dual.width, dual.body_height);
    let canvas_bounds =
        BubbleRect::new(0.0, 0.0, dual.frame.width as f32, dual.frame.height as f32);
    assert!(body_bounds.contains_rect(ack_r));
    assert!(body_bounds.contains_rect(snz_r));
    assert!(canvas_bounds.contains_rect(ack_r));
    assert!(canvas_bounds.contains_rect(snz_r));
    assert!(!ack_r.intersects(snz_r));
    assert!(ack_r.right() < snz_r.x, "两按钮之间应留清晰间距");

    // 命中测试精准区分 Ack / Snooze 与按钮间缝隙。
    let hit_at = |x: f32, y: f32| {
        dual.actions
            .iter()
            .find(|h| h.rect.contains(x, y))
            .map(|h| h.action)
    };
    assert_eq!(
        hit_at(ack_r.x + ack_r.w * 0.5, ack_r.y + ack_r.h * 0.5),
        Some(BubbleAction::Ack)
    );
    assert_eq!(
        hit_at(snz_r.x + snz_r.w * 0.5, snz_r.y + snz_r.h * 0.5),
        Some(BubbleAction::Snooze)
    );
    assert_eq!(
        hit_at((ack_r.right() + snz_r.x) * 0.5, ack_r.y + ack_r.h * 0.5),
        None
    );

    // 窄宽与超长文案封顶下双按钮仍不重叠且保留在气泡与画布内。
    let long = "记得按时吃药喝温水，".repeat(30);
    let bounded = render_speech_bounded(
        SpeechBubble::new(&long, BubbleKind::AckRequired).with_snooze("稍后10分钟再提醒"),
        &font,
        11.0,
        120.0,
        1.0,
        &s,
        Some(180.0),
    )
    .unwrap();
    assert!(bounded.height <= 180.0);
    assert_eq!(bounded.actions.len(), 2);
    let b_ack = bounded.actions[0].rect;
    let b_snz = bounded.actions[1].rect;
    let b_body = BubbleRect::new(0.0, 0.0, bounded.width, bounded.body_height);
    assert!(b_body.contains_rect(b_ack) && b_body.contains_rect(b_snz));
    assert!(!b_ack.intersects(b_snz));
}

#[test]
fn bubble_skins_parse_default_zero_diff_and_distinct_palettes() {
    assert_eq!(BubbleSkin::default(), BubbleSkin::Default);
    for (raw, want) in [
        ("default", Some(BubbleSkin::Default)),
        ("WARM-NOTE", Some(BubbleSkin::WarmNote)),
        ("warm_note", Some(BubbleSkin::WarmNote)),
        ("starlight", Some(BubbleSkin::Starlight)),
        ("night", Some(BubbleSkin::Starlight)),
        ("unknown", None),
    ] {
        assert_eq!(parse_bubble_skin(raw), want, "{raw}");
    }
    assert_eq!(BubbleSkin::Default.as_str(), "default");
    assert_eq!(BubbleSkin::WarmNote.as_str(), "warm-note");
    assert_eq!(BubbleSkin::Starlight.as_str(), "starlight");

    let Ok(font) = Font::load_system() else {
        return;
    };
    let s = BubbleStyle::default();
    let msg = SpeechBubble::new("晚安喵~", BubbleKind::Passive);
    let plain = render_speech(msg, &font, 14.0, 160.0, 1.0, &s).unwrap();
    let def =
        render_speech_with_skin(msg, &font, 14.0, 160.0, 1.0, &s, BubbleSkin::Default).unwrap();
    assert_eq!(plain, def);

    let warm =
        render_speech_with_skin(msg, &font, 14.0, 160.0, 1.0, &s, BubbleSkin::WarmNote).unwrap();
    let star =
        render_speech_with_skin(msg, &font, 14.0, 160.0, 1.0, &s, BubbleSkin::Starlight).unwrap();
    assert_ne!(warm.frame.rgba, def.frame.rgba);
    assert_ne!(star.frame.rgba, def.frame.rgba);
    assert_ne!(warm.frame.rgba, star.frame.rgba);
}

#[test]
fn popover_tail_clamping_and_top_flip_preserve_hit_rects() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let s = BubbleStyle::default();
    let msg = SpeechBubble::new("记得站起来活动一下肩膀", BubbleKind::AckRequired)
        .with_snooze("稍后10分");
    let m = measure_popover(msg, &font, &s);
    assert!(m.width > 0.0 && m.height > m.body_height && m.font_size >= 11.0);

    // 默认 tail_x=None + Bottom 与 render_speech_bounded_with_skin 严格 0-diff。
    let base = render_speech_bounded_with_skin(
        msg,
        &font,
        m.font_size,
        POPOVER_MAX_TEXT_WIDTH,
        1.0,
        &s,
        Some(POPOVER_MAX_HEIGHT),
        BubbleSkin::Default,
    )
    .unwrap();
    let pop_default = render_speech_popover(
        msg,
        &font,
        m.font_size,
        POPOVER_MAX_TEXT_WIDTH,
        1.0,
        &s,
        Some(POPOVER_MAX_HEIGHT),
        BubbleSkin::Default,
        None,
        BubbleTailSide::Bottom,
    )
    .unwrap();
    assert_eq!(base, pop_default);

    // 极端越界 tail_x 被夹紧到圆角内侧安全区，不会撑破圆角。
    let min_x = s.radius + s.tail_half;
    let max_x = base.width - s.radius - s.tail_half;
    let left = render_speech_popover(
        msg,
        &font,
        m.font_size,
        POPOVER_MAX_TEXT_WIDTH,
        1.0,
        &s,
        Some(POPOVER_MAX_HEIGHT),
        BubbleSkin::Default,
        Some(-50.0),
        BubbleTailSide::Bottom,
    )
    .unwrap();
    assert!((left.tail.0 - min_x).abs() < 0.01);
    let right = render_speech_popover(
        msg,
        &font,
        m.font_size,
        POPOVER_MAX_TEXT_WIDTH,
        1.0,
        &s,
        Some(POPOVER_MAX_HEIGHT),
        BubbleSkin::Default,
        Some(999.0),
        BubbleTailSide::Bottom,
    )
    .unwrap();
    assert!((right.tail.0 - max_x).abs() < 0.01);

    // 顶边翻转模式：尾尖 y = 0.0，按钮命中区整体下移 tail_len 并仍在气泡主体与画布内。
    let top = render_speech_popover(
        msg,
        &font,
        m.font_size,
        POPOVER_MAX_TEXT_WIDTH,
        1.0,
        &s,
        Some(POPOVER_MAX_HEIGHT),
        BubbleSkin::Default,
        Some(base.width * 0.5),
        BubbleTailSide::Top,
    )
    .unwrap();
    assert_eq!(top.tail.1, 0.0);
    assert_eq!(top.actions.len(), base.actions.len());
    for (t_hit, b_hit) in top.actions.iter().zip(base.actions.iter()) {
        assert_eq!(t_hit.action, b_hit.action);
        assert!((t_hit.rect.y - (b_hit.rect.y + s.tail_len)).abs() < 0.01);
        assert!(t_hit.rect.bottom() <= top.height);
    }
}
