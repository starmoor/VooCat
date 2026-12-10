//! 窗顶地形关闭放行与遇高窗穿行实验模式（阻挡、窗前过、窗后隐藏、窗后阴影）的集成测试。

use super::{
    terrain_jump::{WIN_SIZE, WORK, force_world_behavior, make_win, world_on_floor},
    *,
};
use crate::{
    behavior::{OccluderStyle, WindowPassMode},
    terrain::{half_win_w, padded_blocker_x},
    world::DebugPatch,
};

mod edge_cases;

pub(super) fn set_windows_and_tick(
    w: &mut World,
    wins: Vec<crate::perceive::WindowInfo>,
    mono: u64,
) {
    w.handle(Event::Tick { now: MonoMs(mono) });
    w.handle(Event::Windows(wins));
    w.handle(Event::Tick {
        now: MonoMs(mono + 16),
    });
}

pub(super) fn set_pass_mode(w: &mut World, mode: WindowPassMode) {
    let mut ov = w.debug_overrides();
    ov.window_pass_mode = mode;
    let _ = w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: None,
        overrides: ov,
    });
}

pub(super) fn set_allow_without_exit(w: &mut World, allow: bool) {
    let mut ov = w.debug_overrides();
    ov.allow_pass_without_exit = allow;
    let _ = w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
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
