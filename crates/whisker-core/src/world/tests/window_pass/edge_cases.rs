//! 窗后穿行的边界场景：右缘左移、相邻连穿、途中折返、贴边拒绝与阻挡原因提示。

use super::*;

#[test]
fn behind_pass_walking_left_from_exact_right_edge_works_for_hide_and_shadow() {
    let tall = Rect::new(WORK.x + 560, 100, 360, 920);
    let (pad_l, pad_r) = padded_blocker_x(tall, 1.0);
    let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    for (mode, expected_style) in [
        (WindowPassMode::BehindHide, OccluderStyle::Hide),
        (WindowPassMode::BehindShadow, OccluderStyle::Shadow),
    ] {
        // 紧贴窗右缘（cur_fx == pad_r）向左走，验证不会误判为从左接近而原地退出。
        let mut w = world_on_floor(pad_r - hw);
        set_windows_and_tick(&mut w, vec![make_win(21, 201, tall)], 100);
        set_pass_mode(&mut w, mode);
        let mut t = 140u64;
        assert!(w.request_walk(-1, MonoMs(t)).is_ok());
        let mut saw_style = false;
        let mut exited = false;
        for _ in 0..500 {
            t += 16;
            w.handle(Event::Tick { now: MonoMs(t) });
            if let Some(occ) = w.window_occluder() {
                assert_eq!(occ.style, expected_style);
                saw_style = true;
            }
            if w.pos.x + hw <= pad_l {
                exited = true;
                break;
            }
        }
        assert!(saw_style, "{mode:?} 从右缘左移应触发遮挡");
        assert!(
            exited,
            "{mode:?} 从右缘左移应完整走出左侧 x={} pad_l={pad_l}",
            w.pos.x
        );
    }
}

#[test]
fn behind_pass_chains_adjacent_windows_and_masks_both() {
    let left_low = Rect::new(WORK.x + 300, WORK.bottom() - 220, 240, 200);
    let right_tall = Rect::new(WORK.x + 560, 100, 300, 920);
    let (pad_l_left, _) = padded_blocker_x(left_low, 1.0);
    let (_, pad_r_right) = padded_blocker_x(right_tall, 1.0);
    let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    let mut w = world_on_floor(pad_r_right - hw);
    set_windows_and_tick(
        &mut w,
        vec![make_win(22, 202, right_tall), make_win(23, 203, left_low)],
        100,
    );
    set_pass_mode(&mut w, WindowPassMode::BehindShadow);
    let mut t = 140u64;
    assert!(w.request_walk(-1, MonoMs(t)).is_ok());
    let mut saw_both = false;
    let mut exited = false;
    for _ in 0..600 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.window_occluders().len() == 2 {
            saw_both = true;
        }
        if w.pos.x + hw <= pad_l_left {
            exited = true;
            break;
        }
    }
    assert!(saw_both, "连穿两窗期间应同时提供两窗遮挡矩形");
    assert!(
        exited,
        "相邻两窗间距不足时应连穿并从最左侧走出 x={} pad_l={pad_l_left}",
        w.pos.x
    );
}

#[test]
fn behind_pass_preserves_occlusion_on_repeat_walk_and_reverses_mid_pass() {
    let tall = Rect::new(WORK.x + 560, 100, 420, 920);
    let (pad_l, pad_r) = padded_blocker_x(tall, 1.0);
    let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    let mut w = world_on_floor(pad_r - hw);
    set_windows_and_tick(&mut w, vec![make_win(24, 204, tall)], 100);
    set_pass_mode(&mut w, WindowPassMode::BehindShadow);
    let mut t = 140u64;
    assert!(w.request_walk(-1, MonoMs(t)).is_ok());
    for _ in 0..160 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.pos.x + hw < pad_r - 120 {
            break;
        }
    }
    assert!(w.window_occluder().is_some());
    // 途中再次点往左走，遮挡态不应被清空。
    assert!(w.request_walk(-1, MonoMs(t + 4)).is_ok());
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert!(w.window_occluder().is_some(), "穿窗途中连点同向应保持遮挡");
    // 途中改为往右走，应保持遮挡并从右侧退出。
    assert!(w.request_walk(1, MonoMs(t + 4)).is_ok());
    let mut exited_right = false;
    for _ in 0..300 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.pos.x + hw >= pad_r {
            exited_right = true;
            break;
        }
        assert!(w.window_occluder().is_some(), "中途折返退出前应保持遮挡");
    }
    assert!(exited_right, "中途折返应从右侧走出 x={}", w.pos.x);
    let _ = pad_l;
}

#[test]
fn behind_pass_flush_cluster_emits_reject_hint_once() {
    let left_flush = Rect::new(WORK.x + 10, WORK.bottom() - 220, 400, 200);
    let right_tall = Rect::new(WORK.x + 430, 100, 300, 920);
    let (_, pad_r_right) = padded_blocker_x(right_tall, 1.0);
    let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    let mut w = world_on_floor(pad_r_right - hw);
    set_windows_and_tick(
        &mut w,
        vec![make_win(25, 205, right_tall), make_win(26, 206, left_flush)],
        100,
    );
    set_pass_mode(&mut w, WindowPassMode::BehindShadow);
    set_allow_without_exit(&mut w, false);
    let mut t = 140u64;
    assert!(w.request_walk(-1, MonoMs(t)).is_ok());
    let mut hint = None;
    for _ in 0..40 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        assert!(w.window_occluder().is_none());
        if hint.is_none() {
            hint = w.take_pass_reject();
        }
    }
    assert!(w.pos.x + hw >= pad_r_right - 1);
    assert!(
        hint.is_some_and(|m| m.contains("左侧") && m.contains("无出口允许钻入")),
        "hint={hint:?}"
    );
    assert!(w.take_pass_reject().is_none(), "提示取出后应清空");
}

#[test]
fn walk_blocked_in_block_mode_reports_stop_reason_once() {
    let tall = Rect::new(WORK.x + 600, 100, 300, 920);
    let (pad_l, _) = padded_blocker_x(tall, 1.0);
    let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    let mut w = world_on_floor(pad_l - hw - 12);
    set_windows_and_tick(&mut w, vec![make_win(27, 207, tall)], 100);
    set_pass_mode(&mut w, WindowPassMode::Block);
    let mut t = 140u64;
    assert!(w.request_walk(1, MonoMs(t)).is_ok());
    let mut reason = None;
    for _ in 0..40 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if reason.is_none() {
            reason = w.take_walk_stop_reason();
        }
    }
    assert!(
        reason.is_some_and(|m| m.contains("右侧") && m.contains("挡住")),
        "reason={reason:?}"
    );
    assert!(w.take_walk_stop_reason().is_none(), "原因取出后应清空");
}
