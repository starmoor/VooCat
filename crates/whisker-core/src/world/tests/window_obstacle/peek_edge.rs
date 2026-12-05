//! 回窝遇窗入睡、窗顶边缘定向跳离与窗后探头遮挡集成测试。

use super::*;

#[test]
fn sleep_walk_to_nest_stops_at_jumpable_window_without_jump_loop() {
    let mut w = world_on_floor(300);
    // 在窝(300)与猫当前位置(1100)之间放一个完全可跳的窗口，模拟回窝途中遇窗。
    let jumpable = Rect::new(560, 860, 320, 160);
    set_windows_and_tick(&mut w, vec![make_win(50, 100, jumpable)], 1500);
    let fy = floor_y(&WORK, &w.rect());
    let mut ov = w.debug_overrides();
    ov.window_pass_mode = WindowPassMode::Block;
    w.apply_debug_patch(DebugPatch {
        needs: crate::stats::Needs {
            fatigue: 85.0,
            ..w.needs()
        },
        personality: w.personality(),
        age_months: f32::NAN,
        pos: Some(Point::new(1100, fy)),
        overrides: ov,
    });
    let mut t = 1600u64;
    let mut jumped = false;
    let mut slept = false;
    for _ in 0..400 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.behavior() == Behavior::Jump {
            jumped = true;
        }
        if w.behavior() == Behavior::Sleep {
            slept = true;
            break;
        }
    }
    assert!(
        !jumped,
        "回窝 Walk(Nest) 遇可跳窗口不应跳上窗导致上下跳死循环"
    );
    assert!(slept, "回窝 Walk(Nest) 应在窗口边缘原地入睡");
    assert!(
        w.debug_trigger_behavior(Behavior::Yawn, MonoMs(t + 16))
            .is_ok(),
        "入睡后非物理强制态应可正常调试触发打哈欠"
    );
}

#[test]
fn window_top_request_walk_at_edge_jumps_in_requested_direction() {
    let win = Rect::new(500, 820, 320, 180);
    let win_y = win.y - foot_off_y(1.0);
    let pad = scale_px(BODY_HALF_W, 1.0);

    // 站在窗顶右缘（safe_r=792, win_x=696）继续向右走 -> 向右跳下回地面。
    let mut w = world_on_floor(300);
    let mut t = 100u64;
    land_cat_on_window(&mut w, 61, 100, win, &mut t);
    w.pos = Point::new(696, win_y);
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });
    t += 16;
    assert!(
        w.request_walk(1, MonoMs(t)).is_ok(),
        "窗顶右缘应允许向右跳离"
    );
    assert!(w.behavior() == Behavior::Jump || w.is_jump_approaching());
    for _ in 0..300 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.support().is_some_and(|s| s.is_work_floor()) {
            break;
        }
    }
    assert!(w.support().is_some_and(|s| s.is_work_floor()));
    assert!(win_to_foot(w.pos, &w.rect(), 1.0).x >= win.right() + pad);

    // 站在窗顶左缘（safe_l=528, win_x=432）继续向左走 -> 向左跳下回地面。
    let mut wl = world_on_floor(300);
    let mut tl = 100u64;
    land_cat_on_window(&mut wl, 62, 100, win, &mut tl);
    wl.pos = Point::new(432, win_y);
    tl += 16;
    wl.handle(Event::Tick { now: MonoMs(tl) });
    tl += 16;
    assert!(
        wl.request_walk(-1, MonoMs(tl)).is_ok(),
        "窗顶左缘应允许向左跳离"
    );
    assert!(wl.behavior() == Behavior::Jump || wl.is_jump_approaching());
    for _ in 0..300 {
        tl += 16;
        wl.handle(Event::Tick { now: MonoMs(tl) });
        if wl.support().is_some_and(|s| s.is_work_floor()) {
            break;
        }
    }
    assert!(wl.support().is_some_and(|s| s.is_work_floor()));
    assert!(win_to_foot(wl.pos, &wl.rect(), 1.0).x <= win.x - pad);

    // 紧贴屏幕右缘的窗顶无法向右跳离，应返回边缘提示。
    let edge_win = Rect::new(1600, 820, 320, 180);
    let mut we = world_on_floor(1200);
    let mut te = 100u64;
    land_cat_on_window(&mut we, 63, 100, edge_win, &mut te);
    we.pos = Point::new(WORK.right() - WIN_SIZE.x, win_y);
    te += 16;
    we.handle(Event::Tick { now: MonoMs(te) });
    te += 16;
    let err = we.request_walk(1, MonoMs(te)).unwrap_err();
    assert!(err.contains("边缘"), "unexpected err: {err}");
}

#[test]
fn floor_walk_can_peek_behind_window_instead_of_always_jumping() {
    let fy = floor_y(&WORK, &Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    let low_win = Rect::new(520, 860, 320, 160);
    let mut peeked = 0u32;
    let mut jumped = 0u32;
    for seed in 1..=64u64 {
        let mut w = World::new(Point::new(200, fy), WIN_SIZE, WORK, seed);
        set_windows_and_tick(&mut w, vec![make_win(20, 200, low_win)], 100);
        let t0 = 100 + SURFACE_STABLE_MS + 200;
        w.handle(Event::Tick { now: MonoMs(t0) });
        w.with_behavior(|b, ctx| {
            b.force_step_for_test(
                PlanStep::new(
                    Behavior::Walk,
                    ActionPayload::walk(Point::new(900, fy), WalkPurpose::Wander),
                    StepFail::Abort,
                ),
                MonoMs(t0),
                ctx,
            );
        });
        let mut t = t0;
        for _ in 0..500 {
            t += 16;
            w.handle(Event::Tick { now: MonoMs(t) });
            if w.behavior() == Behavior::Peek {
                peeked += 1;
                break;
            }
            if w.behavior() == Behavior::Jump || w.is_jump_approaching() {
                jumped += 1;
                break;
            }
        }
    }
    assert!(peeked > 0 && jumped > 0, "peeked={peeked} jumped={jumped}");
}

#[test]
fn peek_occludes_retreats_and_handles_vanish_and_dnd() {
    let win = Rect::new(600, 820, 320, 200);
    // 左侧：pad_l=566 -> retreat_win_x=470，peek_win_x=600-(192-112)=520。
    let mut w = world_on_floor(470);
    set_windows_and_tick(&mut w, vec![make_win(60, 100, win)], 100);
    let mut t = 132u64;
    w.debug_trigger_behavior(Behavior::Peek, MonoMs(t))
        .expect("贴窗左缘应直接进入探头");
    assert_eq!(w.behavior(), Behavior::Peek);
    assert_eq!(w.peek_occluder_rect(), Some(win));
    assert_eq!(w.tracked_window(), Some(60));
    for _ in 0..40 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert!((w.pos.x - 520).abs() <= 1, "pos.x={}", w.pos.x);
    for _ in 0..350 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.behavior() != Behavior::Peek {
            break;
        }
    }
    assert_ne!(w.behavior(), Behavior::Peek);
    assert!((w.pos.x - 470).abs() <= 1, "retreat pos.x={}", w.pos.x);
    assert_eq!(w.peek_occluder_rect(), None);

    // 探头期间窗口消失：退出探头但不瞬移回原位。
    w.clear_action_cooldowns();
    t += 16;
    w.debug_trigger_behavior(Behavior::Peek, MonoMs(t)).unwrap();
    for _ in 0..40 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    let hidden_x = w.pos.x;
    assert!((hidden_x - 520).abs() <= 1);
    w.handle(Event::Windows(vec![]));
    t += 16;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_ne!(w.behavior(), Behavior::Peek);
    assert_eq!(w.pos.x, hidden_x, "窗口消失不应瞬移");

    // 探头期间开启免打扰：退回窗外 470 并返回 MoveWindow，保留空白带。
    w.pos.x = 470;
    t += 16;
    set_windows_and_tick(&mut w, vec![make_win(60, 100, win)], t);
    t += 32;
    w.clear_action_cooldowns();
    w.debug_trigger_behavior(Behavior::Peek, MonoMs(t)).unwrap();
    for _ in 0..40 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert!((w.pos.x - 520).abs() <= 1);
    let fx = w.set_do_not_disturb(true);
    assert_ne!(w.behavior(), Behavior::Peek);
    assert_eq!(w.pos.x, 470);
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::MoveWindow { pos } if pos.x == 470))
    );
    assert!(w.dnd_blank_span().is_some());

    // 距窗边 120px（稳定可跳窗）调试触发探头：先走到窗边再进入探头。
    let mut w2 = world_on_floor(350);
    set_windows_and_tick(&mut w2, vec![make_win(60, 100, win)], 100);
    let mut t2 = 100 + SURFACE_STABLE_MS + 200;
    w2.handle(Event::Tick { now: MonoMs(t2) });
    w2.debug_trigger_behavior(Behavior::Peek, MonoMs(t2))
        .unwrap();
    assert_eq!(w2.behavior(), Behavior::Walk);
    for _ in 0..250 {
        t2 += 16;
        w2.handle(Event::Tick { now: MonoMs(t2) });
        if w2.behavior() == Behavior::Peek {
            break;
        }
    }
    assert_eq!(w2.behavior(), Behavior::Peek);

    // 右侧：win.right()=920, pad_r=954 -> retreat_win_x=858，peek_win_x=920-112=808。
    let mut w3 = world_on_floor(858);
    set_windows_and_tick(&mut w3, vec![make_win(60, 100, win)], 100);
    let mut t3 = 132u64;
    w3.debug_trigger_behavior(Behavior::Peek, MonoMs(t3))
        .unwrap();
    assert_eq!(w3.behavior(), Behavior::Peek);
    for _ in 0..40 {
        t3 += 16;
        w3.handle(Event::Tick { now: MonoMs(t3) });
    }
    assert!((w3.pos.x - 808).abs() <= 1, "right peek pos.x={}", w3.pos.x);
    for _ in 0..350 {
        t3 += 16;
        w3.handle(Event::Tick { now: MonoMs(t3) });
        if w3.behavior() != Behavior::Peek {
            break;
        }
    }
    assert_ne!(w3.behavior(), Behavior::Peek);
    assert!(
        (w3.pos.x - 858).abs() <= 1,
        "right retreat pos.x={}",
        w3.pos.x
    );
}
