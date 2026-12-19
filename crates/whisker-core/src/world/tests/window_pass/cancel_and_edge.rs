//! 窗后穿行贴边拒绝及模式重置、勿扰、拖拽、关闭地形取消回归测试。

use super::*;

#[test]
fn behind_pass_rejects_window_flush_with_screen_edge() {
    // 窗口右缘紧贴工作区右边，对侧没有落脚空间。
    let flush = Rect::new(WORK.right() - 260, 100, 260, 920);
    let (pad_l, _) = padded_blocker_x(flush, 1.0);
    let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    let mut w = world_on_floor(pad_l - hw - 30);
    set_windows_and_tick(&mut w, vec![make_win(14, 104, flush)], 100);
    set_pass_mode(&mut w, WindowPassMode::BehindHide);
    set_allow_without_exit(&mut w, false);

    let mut t = 140u64;
    assert!(w.request_walk(1, MonoMs(t)).is_ok());
    for _ in 0..160 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        assert!(w.window_occluder().is_none(), "贴边窗口不应发起窗后穿行");
    }
    assert!(w.pos.x + hw <= pad_l + 1, "应停在窗口外缘 x={}", w.pos.x);
}

#[test]
fn behind_pass_cancels_on_mode_reset_dnd_drag_and_terrain_off() {
    let start_passing = || {
        let tall = Rect::new(560, 100, 420, 920);
        let (pad_l, _) = padded_blocker_x(tall, 1.0);
        let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
        let mut w = world_on_floor(pad_l - hw - 10);
        set_windows_and_tick(&mut w, vec![make_win(15, 105, tall)], 100);
        set_pass_mode(&mut w, WindowPassMode::BehindShadow);
        let mut t = 140u64;
        assert!(w.request_walk(1, MonoMs(t)).is_ok());
        for _ in 0..80 {
            t += 16;
            w.handle(Event::Tick { now: MonoMs(t) });
            if w.window_occluder().is_some() {
                break;
            }
        }
        assert!(w.window_occluder().is_some());
        (w, t)
    };

    let (mut w1, _) = start_passing();
    set_pass_mode(&mut w1, WindowPassMode::Block);
    assert!(w1.window_occluder().is_none());

    let (mut w1_reset, _) = start_passing();
    set_pass_mode(&mut w1_reset, WindowPassMode::BehindHide);
    set_allow_without_exit(&mut w1_reset, false);
    assert_eq!(
        w1_reset.window_occluder().map(|o| o.style),
        Some(OccluderStyle::Hide)
    );
    w1_reset.clear_debug_overrides();
    assert_eq!(
        w1_reset.debug_overrides().window_pass_mode,
        WindowPassMode::BehindShadow
    );
    assert!(w1_reset.debug_overrides().allow_pass_without_exit);
    assert_eq!(
        w1_reset.window_occluder().map(|o| o.style),
        Some(OccluderStyle::Shadow)
    );

    let (mut w2, _) = start_passing();
    let _ = w2.set_do_not_disturb(true);
    assert!(w2.window_occluder().is_none());

    let (mut w3, _) = start_passing();
    let _ = w3.handle(Event::DragStart { pos: w3.pos });
    assert!(w3.window_occluder().is_none());

    let (mut w4, _) = start_passing();
    let _ = w4.set_window_terrain(false);
    assert!(w4.window_occluder().is_none());
}
