//! 窗顶地形关闭放行与遇高窗穿行实验模式（阻挡、窗前过、窗后隐藏、窗后阴影）的集成测试。

use super::{
    terrain_jump::{WIN_SIZE, WORK, force_world_behavior, make_win, world_on_floor},
    *,
};
use crate::{
    behavior::{OccluderStyle, WindowPassMode},
    gaze::CoverPhase,
    terrain::{TrackedWindow, half_win_w, padded_blocker_x},
    world::DebugPatch,
};

fn set_windows_and_tick(w: &mut World, wins: Vec<crate::perceive::WindowInfo>, mono: u64) {
    w.handle(Event::Tick { now: MonoMs(mono) });
    w.handle(Event::Windows(wins));
    w.handle(Event::Tick {
        now: MonoMs(mono + 16),
    });
}

fn set_pass_mode(w: &mut World, mode: WindowPassMode) {
    let mut ov = w.debug_overrides();
    ov.window_pass_mode = mode;
    let _ = w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        pos: None,
        overrides: ov,
    });
}

fn set_allow_without_exit(w: &mut World, allow: bool) {
    let mut ov = w.debug_overrides();
    ov.allow_pass_without_exit = allow;
    let _ = w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        pos: None,
        overrides: ov,
    });
}

#[test]
fn window_terrain_off_stops_blocking_and_cancels_active_peek() {
    let tall = Rect::new(600, 100, 320, 920);
    let mut w = world_on_floor(360);
    set_windows_and_tick(&mut w, vec![make_win(10, 100, tall)], 100);
    // 先贴近窗左触发探头并确认遮挡矩形生效。
    let (pad_l, pad_r) = padded_blocker_x(tall, 1.0);
    let hw = half_win_w(&w.rect());
    w.pos.x = pad_l - hw;
    w.handle(Event::Tick { now: MonoMs(140) });
    assert!(
        w.debug_trigger_behavior(Behavior::Peek, MonoMs(160))
            .is_ok()
    );
    assert_eq!(w.behavior(), Behavior::Peek);
    assert!(w.window_occluder().is_some());

    // 关闭窗顶地形后立即原地取消探头并清除遮挡，且拒绝再次触发探头。
    let pos_before = w.pos;
    let _ = w.set_window_terrain(false);
    assert_eq!(w.behavior(), Behavior::Idle);
    assert_eq!(w.pos, pos_before);
    assert!(w.window_occluder().is_none());
    assert!(w.peek_occluder_rect().is_none());
    assert!(
        w.debug_trigger_behavior(Behavior::Peek, MonoMs(200))
            .is_err()
    );

    // 地面向右走不再被高窗阻挡，可穿过 pad_r。
    w.pos.x = 360;
    let mut t = 220u64;
    assert!(w.request_walk(1, MonoMs(t)).is_ok());
    let mut crossed_into = false;
    for _ in 0..400 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        let fx = w.pos.x + hw;
        if fx > pad_l + 80 {
            crossed_into = true;
            break;
        }
    }
    assert!(crossed_into, "关闭窗顶地形后应能穿过原障碍窗 x={}", w.pos.x);

    // 追逐光标同样不再被原障碍窗夹停。
    w.pos.x = 360;
    t += 16;
    let _ = w.handle(Event::InputAvailable(true));
    let _ = w.handle(Event::Mouse {
        pos: Point::new(pad_r + 120, 900),
        kind: MouseKind::Move,
        now: MonoMs(t),
    });
    force_world_behavior(&mut w, Behavior::ChaseCursor, MonoMs(t));
    let mut chase_crossed = false;
    for _ in 0..200 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.pos.x + hw > pad_l + 60 {
            chase_crossed = true;
            break;
        }
    }
    assert!(
        chase_crossed,
        "关闭窗顶地形后追逐光标不应被阻挡 x={}",
        w.pos.x
    );
}

#[test]
fn front_mode_passes_tall_window_without_occluder() {
    let tall = Rect::new(600, 100, 260, 920);
    let mut w = world_on_floor(360);
    set_windows_and_tick(&mut w, vec![make_win(11, 101, tall)], 100);
    set_pass_mode(&mut w, WindowPassMode::Front);
    let (pad_l, _) = padded_blocker_x(tall, 1.0);
    let hw = half_win_w(&w.rect());

    let mut t = 140u64;
    assert!(w.request_walk(1, MonoMs(t)).is_ok());
    let mut entered = false;
    for _ in 0..350 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        assert!(w.window_occluder().is_none(), "窗前过不应产生遮挡");
        if w.pos.x + hw > pad_l + 60 {
            entered = true;
            break;
        }
    }
    assert!(entered, "窗前过应直接进入并穿过高窗 x={}", w.pos.x);
}

#[test]
fn behind_hide_and_shadow_extend_target_emit_occluder_and_live_switch() {
    let tall = Rect::new(560, 100, 420, 920);
    let (pad_l, pad_r) = padded_blocker_x(tall, 1.0);
    let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    let mut w = world_on_floor(pad_l - hw - 40);
    set_windows_and_tick(&mut w, vec![make_win(12, 102, tall)], 100);
    set_pass_mode(&mut w, WindowPassMode::BehindHide);

    let mut t = 140u64;
    // request_walk 默认只走 480px，窗宽 420px + 余量需要自动延伸到 pad_r 之外。
    let initial_target = w.request_walk(1, MonoMs(t)).expect("应发起右行");
    assert!(initial_target + hw < pad_r);

    let mut saw_hide = false;
    let mut saw_shadow = false;
    let mut saw_tracked = false;
    let mut exited = false;
    for _ in 0..500 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if let Some(occ) = w.window_occluder() {
            assert_eq!(occ.rect, tall);
            if w.tracked_window() == Some(12) {
                saw_tracked = true;
            }
            if occ.style == OccluderStyle::Hide {
                saw_hide = true;
                set_pass_mode(&mut w, WindowPassMode::BehindShadow);
            } else if occ.style == OccluderStyle::Shadow {
                saw_shadow = true;
            }
        }
        if w.pos.x + hw >= pad_r {
            exited = true;
            break;
        }
    }
    assert!(saw_hide, "应先以 Hide 样式穿行");
    assert!(saw_shadow, "切到 BehindShadow 后应实时切换为 Shadow 样式");
    assert!(saw_tracked, "窗后穿行期间应纳入快通道跟踪");
    assert!(exited, "应完整走出高窗对侧 x={} pad_r={pad_r}", w.pos.x);
    w.handle(Event::Tick {
        now: MonoMs(t + 16),
    });
    assert!(w.window_occluder().is_none(), "走出对侧后应清除遮挡");
}

#[test]
fn behind_pass_clears_without_teleport_when_window_vanishes() {
    let tall = Rect::new(560, 100, 420, 920);
    let (pad_l, _) = padded_blocker_x(tall, 1.0);
    let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    let mut w = world_on_floor(pad_l - hw - 10);
    set_windows_and_tick(&mut w, vec![make_win(13, 103, tall)], 100);
    set_pass_mode(&mut w, WindowPassMode::BehindShadow);

    let mut t = 140u64;
    assert!(w.request_walk(1, MonoMs(t)).is_ok());
    for _ in 0..120 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.window_occluder().is_some() && w.pos.x + hw > pad_l + 40 {
            break;
        }
    }
    assert!(w.window_occluder().is_some());
    let pos_before = w.pos;
    w.handle(Event::WindowTracked {
        id: 13,
        state: None,
        now: MonoMs(t + 10),
    });
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert!(w.window_occluder().is_none(), "窗口消失后应立即清除遮挡");
    assert!(
        (w.pos.x - pos_before.x).abs() <= 20,
        "窗口消失不应瞬移猫 before={} after={}",
        pos_before.x,
        w.pos.x
    );
}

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

fn enter_dead_end_left_cluster_and_rest() -> (World, u64, i32) {
    let left_flush = Rect::new(WORK.x + 10, 100, 420, 920);
    let right_tall = Rect::new(WORK.x + 440, 100, 600, 920);
    let (_, pad_r_right) = padded_blocker_x(right_tall, 1.0);
    let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    let mut w = world_on_floor(pad_r_right - hw);
    set_windows_and_tick(
        &mut w,
        vec![make_win(31, 301, right_tall), make_win(32, 302, left_flush)],
        100,
    );
    let mut t = 140u64;
    assert!(w.request_walk(-1, MonoMs(t)).is_ok());
    for _ in 0..400 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.behavior() == Behavior::Idle {
            break;
        }
    }
    assert_eq!(w.behavior(), Behavior::Idle, "到达自然行走目标后应停驻待机");
    assert!(
        w.pos.x > WORK.x + 80,
        "无出口钻入不应强行延走到屏边 x={}",
        w.pos.x
    );
    assert_eq!(
        w.window_occluder().map(|o| o.style),
        Some(OccluderStyle::Shadow),
        "窗后停驻待机期间应保持暗影遮挡"
    );
    assert_eq!(w.tracked_window(), Some(31), "停驻期间应保持快通道跟踪主窗");
    (w, t, pad_r_right)
}

#[test]
fn window_pass_defaults_to_behind_shadow_and_allows_without_exit() {
    let w = world_on_floor(360);
    let ov = w.debug_overrides();
    assert_eq!(ov.window_pass_mode, WindowPassMode::BehindShadow);
    assert!(ov.allow_pass_without_exit);
}

#[test]
fn dead_end_pass_reveals_cat_when_window_moves_away_or_raises_up() {
    let (mut w_move, mut t1, _) = enter_dead_end_left_cluster_and_rest();
    let pos_move = w_move.pos;
    let left_flush = Rect::new(WORK.x + 10, 100, 420, 920);
    let moved_right = Rect::new(WORK.x + 1400, 100, 600, 920);
    set_windows_and_tick(
        &mut w_move,
        vec![
            make_win(31, 301, moved_right),
            make_win(32, 302, left_flush),
        ],
        t1 + 16,
    );
    t1 += 48;
    w_move.handle(Event::Tick { now: MonoMs(t1) });
    assert!(w_move.window_occluder().is_none(), "横移开主窗后应立即露出");
    assert_eq!(w_move.pos, pos_move, "横移开窗口不应瞬移猫");

    let (mut w_raise, mut t2, _) = enter_dead_end_left_cluster_and_rest();
    let pos_raise = w_raise.pos;
    let raised_right = Rect::new(WORK.x + 440, 100, 600, 200);
    set_windows_and_tick(
        &mut w_raise,
        vec![
            make_win(31, 301, raised_right),
            make_win(32, 302, left_flush),
        ],
        t2 + 16,
    );
    t2 += 48;
    w_raise.handle(Event::Tick { now: MonoMs(t2) });
    assert!(w_raise.window_occluder().is_none(), "抬高主窗后应立即露出");
    assert_eq!(w_raise.pos, pos_raise, "抬高窗口不应瞬移猫");
}

#[test]
fn unchecking_allow_pass_without_exit_clears_sheltered_occlusion_immediately() {
    let (mut w, _, _) = enter_dead_end_left_cluster_and_rest();
    let pos_before = w.pos;
    set_allow_without_exit(&mut w, false);
    assert!(
        w.window_occluder().is_none(),
        "取消勾选无出口允许钻入后应立即解除停驻遮挡"
    );
    assert_eq!(w.pos, pos_before, "解除停驻遮挡不应瞬移猫");
}

#[test]
fn dead_end_cluster_reversing_toward_open_side_exits_cleanly() {
    let (mut w, mut t, pad_r_right) = enter_dead_end_left_cluster_and_rest();
    let hw = half_win_w(&w.rect());
    assert!(w.request_walk(1, MonoMs(t + 16)).is_ok());
    t += 16;
    let mut exited = false;
    for _ in 0..450 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.pos.x + hw >= pad_r_right {
            exited = true;
            break;
        }
        assert!(
            w.window_occluder().is_some(),
            "从窗后折返走出开放侧前应保持遮挡"
        );
    }
    assert!(exited, "向开放侧折返应完整走出 x={}", w.pos.x);
    w.handle(Event::Tick {
        now: MonoMs(t + 16),
    });
    assert!(w.window_occluder().is_none(), "走出后应清除遮挡");
}

#[test]
fn privacy_cover_keeps_sheltered_pass_until_window_leaves() {
    let (mut w, mut t, _) = enter_dead_end_left_cluster_and_rest();
    assert!(w.tracked_windows().len() >= 2, "连穿窗群应跟踪全部窗口");
    t += 16;
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(t),
    });
    assert_ne!(w.cover_phase(), CoverPhase::Off);
    assert!(w.window_occluder().is_some(), "窗后捂眼不应突然弹出到窗前");
    t += 16;
    w.handle(Event::Windows(Vec::new()));
    w.handle(Event::Tick { now: MonoMs(t) });
    assert!(w.window_occluder().is_none(), "捂眼期间窗移走应释放遮挡");
}

#[test]
fn active_pass_absorbs_adjacent_window_and_tracks_secondary() {
    let w1 = Rect::new(500, 100, 300, 920);
    let w2 = Rect::new(820, 100, 300, 920);
    let mut w = world_on_floor(360);
    set_pass_mode(&mut w, WindowPassMode::BehindShadow);
    set_windows_and_tick(&mut w, vec![make_win(10, 100, w1)], 100);
    let mut t = 132u64;
    assert!(w.request_walk(1, MonoMs(t)).is_ok());
    for _ in 0..80 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.window_occluder().is_some() {
            break;
        }
    }
    assert_eq!(w.tracked_windows(), vec![10]);
    t += 16;
    w.handle(Event::Windows(vec![
        make_win(10, 100, w1),
        make_win(20, 200, w2),
    ]));
    w.handle(Event::Tick { now: MonoMs(t) });
    let tracked = w.tracked_windows();
    assert!(
        tracked.contains(&10) && tracked.contains(&20),
        "应动态并入贴靠窗: {tracked:?}"
    );
    let _ = w.take_terrain_recheck();
    let moved = Rect::new(825, 100, 300, 920);
    t += 16;
    w.handle(Event::WindowTracked {
        id: 20,
        state: Some(TrackedWindow {
            id: 20,
            pid: 200,
            rect: moved,
            visible: true,
            minimized: false,
            cloaked: false,
        }),
        now: MonoMs(t),
    });
    assert!(w.take_terrain_recheck(), "次窗快通道位移应触发地形复核");
    assert_eq!(
        w.perception()
            .windows
            .iter()
            .find(|x| x.id == 20)
            .unwrap()
            .rect,
        moved
    );
}
