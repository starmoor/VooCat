//! 免打扰模式、地面窗口避障起跳、跳跃落点注视与窗顶轻落特效的集成测试。

use super::{
    terrain_jump::{
        WIN_SIZE, WORK, force_world_behavior, land_cat_on_window, make_win, world_on_floor,
    },
    *,
};
use crate::{
    behavior::{
        ActionPayload, JumpPhase, PlanStep, StepFail, WalkPurpose, WanderFrequency, WindowPassMode,
    },
    gaze::{GazeMode, GazeTarget},
    geom::floor_y,
    pose::LandingSurface,
    terrain::{BODY_HALF_W, SURFACE_STABLE_MS, foot_off_y, scale_px, win_to_foot},
};

fn set_windows_and_tick(w: &mut World, wins: Vec<crate::perceive::WindowInfo>, mono: u64) {
    w.handle(Event::Tick { now: MonoMs(mono) });
    w.handle(Event::Windows(wins));
    w.handle(Event::Tick {
        now: MonoMs(mono + 16),
    });
}

#[test]
fn landing_fx_distinguishes_window_and_ground_surfaces() {
    let mut w = world_on_floor(300);
    // 窗顶 y=840，脚底地面 y = (1040-288)+246 = 998，高度差 158 <= 280 可跳。
    let win_rect = Rect::new(560, 840, 360, 180);
    set_windows_and_tick(&mut w, vec![make_win(10, 100, win_rect)], 100);
    // 站窗外发起跳跃（sim-jump 忽略稳定门控）。
    let cand = w.request_jump(Some(10), MonoMs(200)).expect("应能规划跳窗");
    assert!(
        cand.takeoff_x <= win_rect.x - scale_px(BODY_HALF_W, 1.0),
        "窗外起跳点不应进入窗内：takeoff={} rect_x={}",
        cand.takeoff_x,
        win_rect.x
    );

    // 推进至落地窗顶瞬间，检查 LandingSurface::Window 且 landing_dust == 0。
    let mut t = 216u64;
    let mut saw_win_fx = false;
    let mut fx_end_at = None;
    for _ in 0..400 {
        w.handle(Event::Tick { now: MonoMs(t) });
        let p = w.pose(MonoMs(t));
        if w.support().is_some_and(|s| s.window_id() == Some(10)) {
            if p.ground_alpha > 0.01 {
                assert_eq!(p.landing_surface, LandingSurface::Window);
                assert_eq!(p.landing_dust, 0.0, "窗顶落地不应有扬尘");
                saw_win_fx = true;
            } else if saw_win_fx && fx_end_at.is_none() {
                fx_end_at = Some(t);
                break;
            }
        }
        t += 16;
    }
    assert!(saw_win_fx, "落地窗顶后应触发 Window 落地特效");
    assert!(fx_end_at.is_some(), "窗顶落地特效应在 340ms 内结束");

    // 关闭免打扰后开启免打扰，猫应从窗顶安全下落回地面并触发 Ground 特效（含扬尘）。
    w.set_do_not_disturb(true);
    let mut saw_ground_fx = false;
    for _ in 0..300 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        let p = w.pose(MonoMs(t));
        if w.support().is_some_and(|s| s.is_work_floor()) && p.ground_alpha > 0.01 {
            assert_eq!(p.landing_surface, LandingSurface::Ground);
            assert!(p.landing_dust > 0.0, "地面落地应保留扬尘特效");
            saw_ground_fx = true;
            break;
        }
    }
    assert!(saw_ground_fx, "落回地面后应触发 Ground 落地特效");
}

#[test]
fn dnd_clips_blank_span_blocks_jump_and_reanchors_on_drag() {
    let mut w = world_on_floor(800); // foot_x = 896
    // 左右各放一个障碍窗，留出 [734, 1006] 空白带。
    let left_win = Rect::new(400, 820, 300, 200); // right=700, pad_r=734
    let right_win = Rect::new(1040, 820, 300, 200); // x=1040, pad_l=1006
    set_windows_and_tick(
        &mut w,
        vec![make_win(1, 10, left_win), make_win(2, 11, right_win)],
        100,
    );
    w.set_do_not_disturb(true);
    assert!(w.do_not_disturb());
    assert_eq!(w.tracked_window(), None);
    assert!(
        w.terrain().platforms().iter().all(|p| p.id.is_work_floor()),
        "免打扰开启后地形应隐藏所有窗顶平台"
    );
    assert!(w.request_jump(Some(1), MonoMs(200)).is_err());

    let span = w.dnd_blank_span().expect("锚点在空白带内");
    assert_eq!(
        span,
        (766, 1006),
        "左侧受 DND_RADIUS(130) 限制，右侧受窗口限制"
    );

    // 强制拖进右窗内部松手：免打扰重锚后 dnd_blank_span 应为 None。
    let start_pos = w.pos;
    w.handle(Event::DragStart { pos: start_pos });
    w.handle(Event::DragDelta { dx: 300, dy: 0 });
    w.handle(Event::DragEnd);
    assert_eq!(w.dnd_blank_span(), None, "锚点落在窗口内时应原地待机");

    // 拖到右侧空白处 (foot_x ~ 1600) 松手并落地，锚点应更新到新位置。
    let mid_pos = w.pos;
    w.handle(Event::DragStart { pos: mid_pos });
    w.handle(Event::DragDelta { dx: 400, dy: 0 });
    w.handle(Event::DragEnd);
    let span2 = w.dnd_blank_span().expect("新位置在空白带内");
    let fx = win_to_foot(w.pos, &w.rect(), 1.0).x;
    assert!(fx >= span2.0 && fx <= span2.1);

    // 正常频率散步也不得越出 dnd_span。
    w.set_wander(WanderFrequency::Normal);
    let mut t = 500u64;
    for _ in 0..800 {
        w.handle(Event::Tick { now: MonoMs(t) });
        let cur_fx = win_to_foot(w.pos, &w.rect(), 1.0).x;
        assert!(
            cur_fx >= span2.0 - 1 && cur_fx <= span2.1 + 1,
            "免打扰散步越界：cur_fx={cur_fx} span={span2:?}"
        );
        t += 50;
    }
}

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

#[test]
fn gaze_locks_onto_jump_target_and_ignores_far_cursor_in_action_mode() {
    let mut w = world_on_floor(300);
    assert_eq!(w.gaze_mode(), GazeMode::Action);
    w.handle(Event::InputAvailable(true));
    w.handle(Event::Cursor {
        pos: Point::new(1700, 200),
        on_body: false,
    });
    for i in 1..=80u64 {
        w.handle(Event::Tick {
            now: MonoMs(i * 50),
        });
        assert_ne!(
            w.gaze_target(),
            GazeTarget::Cursor,
            "Action 模式应忽略远距光标"
        );
    }

    // 放一个窗并把光标贴在猫左侧近处，发起向右跳窗：助跑/蓄力/飞行期必须盯着跳跃落点而非光标。
    let win_rect = Rect::new(560, 840, 320, 180);
    set_windows_and_tick(&mut w, vec![make_win(30, 300, win_rect)], 5000);
    w.handle(Event::Cursor {
        pos: Point::new(260, 900),
        on_body: false,
    });
    let cand = w.request_jump(Some(30), MonoMs(5100)).unwrap();
    let expected = Point::new(cand.land_x, cand.land_y);
    let mut saw_approach = false;
    let mut saw_antic = false;
    let mut saw_flight = false;
    let mut t = 5116u64;
    for _ in 0..400 {
        w.handle(Event::Tick { now: MonoMs(t) });
        let beh = w.behavior();
        let phase = w.behavior.jump_phase();
        if beh == Behavior::Walk {
            assert_eq!(w.gaze_target(), GazeTarget::External(expected));
            saw_approach = true;
        } else if matches!(phase, Some(JumpPhase::Anticipation)) {
            assert_eq!(w.gaze_target(), GazeTarget::External(expected));
            saw_antic = true;
        } else if matches!(phase, Some(JumpPhase::Flight)) {
            assert_eq!(w.gaze_target(), GazeTarget::External(expected));
            saw_flight = true;
        } else if w.support().is_some_and(|s| s.window_id() == Some(30)) {
            break;
        }
        t += 16;
    }
    assert!(
        saw_approach && saw_antic && saw_flight,
        "应依次经历助跑、蓄力与飞行并锁定落点视线"
    );
    let _ = foot_off_y(1.0);
}

#[test]
fn request_walk_starts_walk_and_respects_dnd_bounds() {
    let mut w = world_on_floor(400);
    set_windows_and_tick(&mut w, vec![], 100);
    let target = w.request_walk(1, MonoMs(132)).expect("空旷地面应允许右走");
    assert!(target > 400);
    assert_eq!(w.behavior(), Behavior::Walk);
    assert!(w.request_walk(0, MonoMs(148)).is_err());

    // 空旷地面开启免打扰后，向右走目标应被夹在空白区右缘内（foot_x=496 -> 626，win_x<=530）。
    let _ = w.set_do_not_disturb(true);
    let clamped = w
        .request_walk(1, MonoMs(164))
        .expect("空白区内应允许短距右走");
    assert!(clamped <= 530, "clamped={clamped}");

    // 被窗口包围后开免打扰，应拒绝原地起走。
    let _ = w.set_do_not_disturb(false);
    let enclosing = Rect::new(350, 840, 360, 180);
    set_windows_and_tick(&mut w, vec![make_win(40, 100, enclosing)], 200);
    let _ = w.set_do_not_disturb(true);
    let err = w.request_walk(1, MonoMs(232)).unwrap_err();
    assert!(err.contains("免打扰"), "unexpected err: {err}");
}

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
