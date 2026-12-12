//! 全屏与最大化背景墙遮挡、探头取消、跨屏独立与回弹跳过的集成测试。

use super::*;

fn make_fullscreen(id: u64, pid: u32, rect: Rect) -> WindowInfo {
    let mut w = make_win(id, pid, rect);
    w.fullscreen = true;
    w
}

fn walk_until_occluded(rect: Rect, start_x: i32) -> (World, u64) {
    let mut w = world_on_floor(start_x);
    set_pass_mode(&mut w, WindowPassMode::BehindShadow);
    set_windows_and_tick(&mut w, vec![make_win(10, 100, rect)], 100);
    let mut t = 132u64;
    assert!(w.request_walk(1, MonoMs(t)).is_ok());
    for _ in 0..80 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.window_occluder().is_some() {
            return (w, t);
        }
    }
    panic!("未在预期步数内进入窗后穿行遮挡态");
}

#[test]
fn fullscreen_and_maximized_hide_floating_window_while_popup_still_occludes() {
    let hidden = Rect::new(520, 420, 320, 600);
    let popup = Rect::new(1020, 420, 260, 600);
    let fs = make_fullscreen(90, 900, Rect::new(0, 0, 1920, 1080));
    let max_inset = make_win(91, 901, Rect::new(2, 2, WORK.w - 4, WORK.h - 4));

    for wall in [fs, max_inset] {
        let list = vec![
            make_win(20, 200, popup),
            wall.clone(),
            make_win(10, 100, hidden),
        ];
        let mut w = world_on_floor(360);
        set_windows_and_tick(&mut w, list, 100);
        let hidden_id = SurfaceId::WindowTop { id: 10, pid: 100 };
        let popup_id = SurfaceId::WindowTop { id: 20, pid: 200 };
        assert!(w.terrain().window_rect_of(hidden_id).is_none());
        assert!(w.terrain().window_rect_of(popup_id).is_some());

        let mut t = 132u64;
        let mut saw_hidden = false;
        assert!(w.request_walk(1, MonoMs(t)).is_ok());
        for _ in 0..220 {
            t += 16;
            w.handle(Event::Tick { now: MonoMs(t) });
            if w.window_occluders().iter().any(|o| o.rect == hidden) {
                saw_hidden = true;
            }
        }
        assert!(!saw_hidden, "背景墙后的悬空窗不应产生遮挡阴影");

        // 背景墙上方悬浮小窗仍正常产生阴影且仅包含该小窗。
        let (pad_l, _) = padded_blocker_x(popup, 1.0);
        let hw = half_win_w(&w.rect());
        let (mut wp, mut tp) = (world_on_floor(pad_l - hw - 10), 100u64);
        set_windows_and_tick(
            &mut wp,
            vec![make_win(20, 200, popup), wall, make_win(10, 100, hidden)],
            tp,
        );
        tp += 32;
        assert!(wp.request_walk(1, MonoMs(tp)).is_ok());
        for _ in 0..80 {
            tp += 16;
            wp.handle(Event::Tick { now: MonoMs(tp) });
            if !wp.window_occluders().is_empty() {
                break;
            }
        }
        let occs = wp.window_occluders();
        assert_eq!(occs.len(), 1);
        assert_eq!(occs[0].rect, popup);
        assert_eq!(occs[0].style, OccluderStyle::Shadow);
    }
}

#[test]
fn entering_backdrop_clears_walk_and_sheltered_shadow_immediately() {
    let tall = Rect::new(500, 100, 300, 920);
    let fs = make_fullscreen(90, 900, Rect::new(0, 0, 1920, 1080));
    let max = make_win(91, 901, WORK);

    for wall in [fs.clone(), max.clone()] {
        let (mut w, _) = walk_until_occluded(tall, 360);
        let pos_before = w.pos;
        w.handle(Event::Windows(vec![wall, make_win(10, 100, tall)]));
        // 未推进 Tick 前即刻清空遮挡与跟踪，且不瞬移。
        assert!(w.window_occluders().is_empty());
        assert!(w.tracked_windows().is_empty());
        assert_eq!(w.pos, pos_before);
    }

    // 非行走窗后停驻态在最大化/全屏切入后同样即时清除阴影。
    let (mut w, mut t, _) = enter_dead_end_left_cluster_and_rest();
    let pos_before = w.pos;
    let left_flush = Rect::new(WORK.x + 10, 100, 420, 920);
    let right_tall = Rect::new(WORK.x + 440, 100, 600, 920);
    w.handle(Event::Windows(vec![
        max,
        make_win(31, 301, right_tall),
        make_win(32, 302, left_flush),
    ]));
    assert!(w.window_occluders().is_empty());
    assert!(w.tracked_windows().is_empty());
    assert_eq!(w.pos, pos_before);
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert!(w.window_occluders().is_empty());

    // 连穿集群中仅前窗被背景墙遮住时，即时丢弃前窗并仅保留背景墙前的后窗。
    let w1 = Rect::new(500, 100, 300, 920);
    let w2 = Rect::new(820, 100, 300, 920);
    let (mut wc, mut tc) = walk_until_occluded(w1, 360);
    wc.handle(Event::Windows(vec![
        make_win(10, 100, w1),
        make_win(20, 200, w2),
    ]));
    tc += 16;
    wc.handle(Event::Tick { now: MonoMs(tc) });
    assert!(wc.tracked_windows().contains(&20));
    wc.handle(Event::Windows(vec![
        make_win(20, 200, w2),
        fs,
        make_win(10, 100, w1),
    ]));
    let occs = wc.window_occluders();
    assert_eq!(
        occs.iter().map(|o| o.rect).collect::<Vec<_>>(),
        vec![w2],
        "仅前窗被背景墙遮住后应保留背景墙前的后窗"
    );
}

#[test]
fn backdrop_cancels_peek_and_tracked_maximize_clears_shadow_immediately() {
    let tall = Rect::new(600, 100, 320, 920);
    let (pad_l, _) = padded_blocker_x(tall, 1.0);
    let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));

    // 探头期间切入全屏背景墙：原地退回 Idle，无 Tick 延迟。
    let mut w = world_on_floor(pad_l - hw);
    set_windows_and_tick(&mut w, vec![make_win(10, 100, tall)], 100);
    assert!(
        w.debug_trigger_behavior(Behavior::Peek, MonoMs(140))
            .is_ok()
    );
    let pos_before = w.pos;
    w.handle(Event::Windows(vec![
        make_fullscreen(90, 900, Rect::new(0, 0, 1920, 1080)),
        make_win(10, 100, tall),
    ]));
    assert_eq!(w.behavior(), Behavior::Idle);
    assert!(w.window_occluders().is_empty());
    assert_eq!(w.pos, pos_before);

    // 探头目标窗自身通过快通道最大化：立即取消探头并请求全量地形复核。
    let mut wp = world_on_floor(pad_l - hw);
    set_windows_and_tick(&mut wp, vec![make_win(10, 100, tall)], 100);
    assert!(
        wp.debug_trigger_behavior(Behavior::Peek, MonoMs(140))
            .is_ok()
    );
    let _ = wp.take_terrain_recheck();
    wp.handle(Event::WindowTracked {
        id: 10,
        state: Some(tracked(10, 100, WORK)),
        now: MonoMs(180),
    });
    assert_eq!(wp.behavior(), Behavior::Idle);
    assert!(wp.window_occluders().is_empty());
    assert!(wp.take_terrain_recheck());

    // 穿行遮挡窗自身通过快通道最大化：立即清阴影与跟踪并请求全量复核。
    let (mut ww, t) = walk_until_occluded(Rect::new(500, 100, 300, 920), 360);
    let _ = ww.take_terrain_recheck();
    ww.handle(Event::WindowTracked {
        id: 10,
        state: Some(tracked(10, 100, WORK)),
        now: MonoMs(t + 16),
    });
    assert!(ww.window_occluders().is_empty());
    assert!(ww.tracked_windows().is_empty());
    assert!(ww.take_terrain_recheck());
}

#[test]
fn other_monitor_fullscreen_and_dnd_over_maximized_behave_cleanly() {
    let left = Rect::new(0, 0, 1920, 1040);
    let right = Rect::new(1920, 0, 1920, 1040);
    let mut w = World::new(Point::new(360, 752), WIN_SIZE, left, 1);
    w.handle(Event::Layout {
        size: WIN_SIZE,
        work: Rect::new(0, 0, 3840, 1040),
        areas: vec![left, right],
        head_offset: Point::new(96, 96),
        scale: 1.0,
    });
    let tall_left = Rect::new(500, 100, 300, 920);
    let other_fs = make_fullscreen(99, 999, Rect::new(1912, 0, 1928, 1080));
    set_windows_and_tick(&mut w, vec![other_fs, make_win(10, 100, tall_left)], 100);
    let mut t = 132u64;
    assert!(w.request_walk(1, MonoMs(t)).is_ok());
    for _ in 0..80 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.window_occluder().is_some() {
            break;
        }
    }
    assert_eq!(w.window_occluder().map(|o| o.rect), Some(tall_left));

    // 最大化背景墙挡住地面旧窗时，免打扰空白活动带仍正常可用。
    let mut wd = world_on_floor(600);
    set_windows_and_tick(
        &mut wd,
        vec![make_win(91, 901, WORK), make_win(10, 100, tall_left)],
        100,
    );
    let _ = wd.set_do_not_disturb(true);
    let span = wd.dnd_blank_span();
    assert!(span.is_some_and(|(l, r)| r - l >= 100), "span={span:?}");
}

#[test]
fn restore_peek_pos_skips_window_hidden_behind_backdrop() {
    let tall = Rect::new(600, 100, 320, 920);
    let surf = SurfaceId::WindowTop { id: 10, pid: 100 };
    let hw = half_win_w(&Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    let enclosed_x = 660 - hw;
    let retreat_x = 480;

    // 被最大化或全屏背景墙遮挡的原探头窗不应触发横向回弹。
    for wall in [
        make_win(91, 901, WORK),
        make_fullscreen(90, 900, Rect::new(0, 0, 1920, 1080)),
    ] {
        let mut w = world_on_floor(enclosed_x);
        set_windows_and_tick(&mut w, vec![wall, make_win(10, 100, tall)], 100);
        assert!(w.restore_peek_pos_if_enclosed(surf, retreat_x).is_none());
        assert_eq!(w.pos.x, enclosed_x);
    }

    // 仍位于背景墙前的悬浮探头窗照常回弹至安全 retreat_x。
    let mut w = world_on_floor(enclosed_x);
    set_windows_and_tick(
        &mut w,
        vec![make_win(10, 100, tall), make_win(91, 901, WORK)],
        100,
    );
    assert!(w.restore_peek_pos_if_enclosed(surf, retreat_x).is_some());
    assert_eq!(w.pos.x, retreat_x);
}
