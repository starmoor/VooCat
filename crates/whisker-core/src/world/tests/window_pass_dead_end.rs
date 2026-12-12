//! 窗后穿行无出口死胡同集群、默认值、退出露出与副窗跟踪的集成测试。

use super::{
    terrain_jump::{WIN_SIZE, WORK, make_win, tracked, world_on_floor},
    window_pass::{set_allow_without_exit, set_pass_mode, set_windows_and_tick},
    *,
};
use crate::{
    behavior::{OccluderStyle, WindowPassMode},
    gaze::CoverPhase,
    perceive::WindowInfo,
    terrain::{SurfaceId, TrackedWindow, half_win_w, padded_blocker_x},
};

mod backdrop;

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
