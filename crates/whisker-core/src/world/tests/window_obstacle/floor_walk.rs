//! 地面行走遇窗避障起跳、不可跳高窗边缘停驻抬头、追鼠标避障与回窝原地入睡测试。

use super::*;

#[test]
fn floor_walk_jumps_over_reachable_window_and_stops_at_tall_window() {
    let mut w = world_on_floor(200); // foot_x = 296
    let low_win = Rect::new(520, 860, 320, 160); // pad_l = 486
    set_windows_and_tick(&mut w, vec![make_win(20, 200, low_win)], 100);
    // 等待超过 1200ms 稳定门控。
    let t0 = 100 + SURFACE_STABLE_MS + 200;
    w.handle(Event::Tick { now: MonoMs(t0) });

    let fy = floor_y(&WORK, &Rect::new(0, 0, WIN_SIZE.x, WIN_SIZE.y));
    w.behavior.set_peek_cooldown_for_test(MonoMs(t0), 60_000);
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
    let mut t = t0 + 16;
    let mut landed_on_win = false;
    let pad_l = low_win.x - scale_px(BODY_HALF_W, 1.0);
    for _ in 0..500 {
        w.handle(Event::Tick { now: MonoMs(t) });
        if w.support().is_some_and(|s| s.is_work_floor()) {
            let fx = win_to_foot(w.pos, &w.rect(), 1.0).x;
            assert!(
                fx <= pad_l,
                "在地面行走时不应穿入可跳窗内部：fx={fx} pad_l={pad_l}"
            );
        }
        if w.support().is_some_and(|s| s.window_id() == Some(20)) {
            landed_on_win = true;
            break;
        }
        t += 16;
    }
    assert!(landed_on_win, "靠近可跳稳定窗时应从窗外跳上窗顶");

    // 不可跳高窗（顶边 y=300，高差 698 > 280）：应停在边缘并抬头看窗顶。
    let mut w2 = world_on_floor(260); // foot_x = 356
    let tall_win = Rect::new(500, 300, 300, 720); // pad_l = 466
    set_windows_and_tick(&mut w2, vec![make_win(21, 201, tall_win)], 100);
    let mut ov = w2.debug_overrides();
    ov.window_pass_mode = WindowPassMode::Block;
    w2.apply_debug_patch(DebugPatch {
        needs: w2.needs(),
        personality: w2.personality(),
        age_months: f32::NAN,
        pos: None,
        overrides: ov,
    });
    let t1 = 100 + SURFACE_STABLE_MS + 200;
    w2.handle(Event::Tick { now: MonoMs(t1) });
    w2.behavior.set_peek_cooldown_for_test(MonoMs(t1), 60_000);
    w2.with_behavior(|b, ctx| {
        b.force_step_for_test(
            PlanStep::new(
                Behavior::Walk,
                ActionPayload::walk(Point::new(900, fy), WalkPurpose::Wander),
                StepFail::Abort,
            ),
            MonoMs(t1),
            ctx,
        );
    });
    let mut saw_glance = false;
    let mut t2 = t1 + 16;
    for _ in 0..250 {
        w2.handle(Event::Tick { now: MonoMs(t2) });
        let fx = win_to_foot(w2.pos, &w2.rect(), 1.0).x;
        assert!(fx <= 466, "不应穿入不可跳高窗：fx={fx}");
        if matches!(w2.gaze_target(), GazeTarget::External(p) if p.y == tall_win.y) {
            saw_glance = true;
        }
        t2 += 16;
    }
    assert!(saw_glance, "停在不可跳高窗边缘时应抬头看窗顶");

    // ChaseCursor 也不能穿过障碍窗。
    force_world_behavior(&mut w2, Behavior::ChaseCursor, MonoMs(t2));
    w2.handle(Event::Cursor {
        pos: Point::new(1100, 900),
        on_body: false,
    });
    for _ in 0..120 {
        t2 += 16;
        w2.handle(Event::Tick { now: MonoMs(t2) });
        let fx = win_to_foot(w2.pos, &w2.rect(), 1.0).x;
        assert!(fx <= 466, "追鼠标不应穿入障碍窗：fx={fx}");
    }

    // Walk(Nest) 被不可跳高窗挡住时，停在边缘原地入睡。
    w2.with_behavior(|b, ctx| {
        b.force_step_for_test(
            PlanStep::new(
                Behavior::Walk,
                ActionPayload::walk(Point::new(1000, fy), WalkPurpose::Nest),
                StepFail::Abort,
            ),
            MonoMs(t2),
            ctx,
        );
    });
    let mut slept = false;
    for _ in 0..120 {
        t2 += 16;
        w2.handle(Event::Tick { now: MonoMs(t2) });
        let fx = win_to_foot(w2.pos, &w2.rect(), 1.0).x;
        assert!(fx <= 466, "回窝行走不应穿入障碍窗：fx={fx}");
        if w2.behavior() == Behavior::Sleep {
            slept = true;
            break;
        }
    }
    assert!(slept, "回窝被不可跳窗挡住后应在边缘原地入睡");
}
