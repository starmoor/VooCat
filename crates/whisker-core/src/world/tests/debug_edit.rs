//! 内核调试覆写、跳跃包络/权重接口、门控诊断、最高窗失败原因与动作直触的单元测试。

use super::*;
use crate::{
    behavior::{ActionWeights, AmbientAction, Behavior, USE_FIXED_DEV_WEIGHTS},
    effect::Effect,
    gaze::CoverPhase,
    geom::floor_y,
    onboard::OnboardAct,
    perceive::WindowInfo,
    stats::Personality,
    terrain::{JumpEnvelope, MAX_JUMP_HOPS, SurfaceId, USE_FIXED_DEV_ENVELOPE},
    world::{DebugOverrides, DebugPatch, MAX_DEBUG_JUMP_HOPS},
};

const WORK: Rect = Rect {
    x: 0,
    y: 0,
    w: 1920,
    h: 1040,
};
const WIN_SIZE: Point = Point { x: 192, y: 288 };

fn make_win(id: u64, rect: Rect) -> WindowInfo {
    WindowInfo {
        id,
        pid: 1000 + id as u32,
        rect,
        title: format!("Win-{id}"),
        app: "app.exe".into(),
        category: crate::apps::Category::Other,
        minimized: false,
        fullscreen: false,
    }
}

fn world_on_floor(x: i32) -> World {
    let fy = floor_y(&WORK, &Rect::new(x, 0, WIN_SIZE.x, WIN_SIZE.y));
    let mut w = World::new(Point::new(x, fy), WIN_SIZE, WORK, 7);
    w.handle(Event::Tick { now: MonoMs(100) });
    w
}

#[test]
fn direct_edit_pos_move_and_non_finite_preservation() {
    let mut w = world_on_floor(300);
    let fy = w.pos.y;
    let before_n = w.needs();
    let before_p = w.personality();
    let mut next_n = before_n;
    next_n.hunger = 82.0;
    next_n.fatigue = f32::NAN;
    let mut next_p = before_p;
    next_p.temperament = 91.0;
    next_p.curious = f32::INFINITY;
    let ov = DebugOverrides {
        mood: Some(f32::NEG_INFINITY),
        body_weight_kg: Some(6.2),
        ..Default::default()
    };
    let effects = w.apply_debug_patch(DebugPatch {
        needs: next_n,
        personality: next_p,
        age_months: f32::NAN,
        pos: Some(Point::new(620, fy)),
        overrides: ov,
    });
    assert_eq!(w.needs().hunger, 82.0);
    // 非有限输入必须保留原值，不能被 stats::clamp 改成 50.0。
    assert_eq!(w.needs().fatigue, before_n.fatigue);
    assert_eq!(w.personality().temperament, 91.0);
    assert_eq!(w.personality().curious, before_p.curious);
    assert_eq!(w.debug_overrides().mood, None);
    assert_eq!(w.debug_overrides().body_weight_kg, Some(6.2));
    assert_eq!(w.effective_body_weight_kg(), 6.2);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::MoveWindow { pos } if pos.x == 620))
    );

    // 坐标未变时不发 MoveWindow。
    let cur = w.pos;
    let no_move = w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: Some(cur),
        overrides: w.debug_overrides(),
    });
    assert!(no_move.is_empty());
}

#[test]
fn overrides_revert_and_are_excluded_from_snapshot() {
    let mut w = world_on_floor(300);
    let snap_before = w.snapshot();
    let calc_weight = w.computed_body_weight_kg();
    let calc_mood = w.computed_mood();
    let mut ov = DebugOverrides {
        body_weight_kg: Some(9.5),
        mood: Some(-0.75),
        hop_min_dx: Some(200.0),
        hop_max_dx: Some(120.0),
        max_jump_hops: Some(99),
        ..DebugOverrides::default()
    };
    w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: None,
        overrides: ov,
    });
    assert_eq!(w.effective_body_weight_kg(), 9.5);
    assert_eq!(w.mood(), -0.75);
    assert_eq!(w.effective_jump_envelope().hop_max_dx, 200.0);
    assert_eq!(w.effective_max_jump_hops(), MAX_DEBUG_JUMP_HOPS);
    // 临时覆写绝不进入 Snapshot。
    assert_eq!(w.snapshot(), snap_before);

    ov.max_jump_hops = Some(0);
    ov.mood = None;
    w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: None,
        overrides: ov,
    });
    assert_eq!(w.effective_max_jump_hops(), 1);
    assert_eq!(w.mood(), calc_mood);

    w.clear_debug_overrides();
    assert_eq!(w.effective_body_weight_kg(), calc_weight);
    assert_eq!(w.effective_max_jump_hops(), MAX_JUMP_HOPS);
    assert_eq!(
        w.debug_overrides().use_fixed_jump_envelope,
        USE_FIXED_DEV_ENVELOPE
    );
    assert_eq!(
        w.debug_overrides().use_fixed_action_weights,
        USE_FIXED_DEV_WEIGHTS
    );
}

#[test]
fn jump_envelope_toggle_and_override_unlock_tall_window() {
    let mut w = world_on_floor(300);
    let wf_y = w.terrain().work_floor().y;
    let tall_y = wf_y - 400;
    let win = make_win(11, Rect::new(520, tall_y, 320, 420));
    w.handle(Event::Windows(vec![win]));
    assert_eq!(w.effective_jump_envelope(), JumpEnvelope::DEV_FIXED);
    assert_eq!(
        w.request_jump_highest(MonoMs(200)).unwrap_err(),
        crate::behavior::JumpRejectReason::EnvelopeOut
    );
    let summary = w.terrain_debug_summary(MonoMs(200));
    assert_eq!(summary.nearest_unreachable, Some((11, tall_y, 400)));

    // 切换为按体重/肌肉计算。
    let mut ov = w.debug_overrides();
    ov.use_fixed_jump_envelope = false;
    ov.body_weight_kg = Some(2.5);
    let mut n = w.needs();
    n.muscle = 90.0;
    w.apply_debug_patch(DebugPatch {
        needs: n,
        personality: w.personality(),
        age_months: f32::NAN,
        pos: None,
        overrides: ov,
    });
    assert_eq!(w.base_jump_envelope(), JumpEnvelope::from_body(2.5, 90.0));
    assert!(w.effective_jump_envelope().up_max_y > JumpEnvelope::DEV_FIXED.up_max_y);

    // 单项覆写 up_max_y=450 使 400px 窗口可达，撤销后恢复不可达。
    ov.up_max_y = Some(450.0);
    w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: None,
        overrides: ov,
    });
    assert!(w.request_jump_highest(MonoMs(300)).is_ok());

    ov.up_max_y = None;
    ov.use_fixed_jump_envelope = true;
    w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: Some(Point::new(300, floor_y(&WORK, &w.rect()))),
        overrides: ov,
    });
    assert_eq!(
        w.request_jump_highest(MonoMs(400)).unwrap_err(),
        crate::behavior::JumpRejectReason::EnvelopeOut
    );
}

#[test]
fn highest_jump_miss_reasons_cover_all_four_cases() {
    let mut w = world_on_floor(300);
    let wf_y = w.terrain().work_floor().y;
    let err = w.request_jump_highest(MonoMs(150)).unwrap_err();
    assert_eq!(err, crate::behavior::JumpRejectReason::NoWindow);
    assert_eq!(err.to_string(), "当前没有可跳的窗口");

    let high_y = wf_y - 450;
    let low_y = wf_y - 120;
    w.handle(Event::Windows(vec![
        make_win(2, Rect::new(560, high_y, 320, 480)),
        make_win(1, Rect::new(100, low_y, 360, 150)),
    ]));
    // 直接放到低窗顶上。
    let low_win_y = low_y - crate::terrain::foot_off_y(1.0);
    w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: Some(Point::new(180, low_win_y)),
        overrides: w.debug_overrides(),
    });
    assert!(matches!(
        w.support(),
        Some(SurfaceId::WindowTop { id: 1, .. })
    ));
    assert_eq!(
        w.request_jump_highest(MonoMs(250)).unwrap_err(),
        crate::behavior::JumpRejectReason::HigherEnvelopeOut
    );
    let summary = w.terrain_debug_summary(MonoMs(250));
    assert_eq!(
        summary.nearest_unreachable,
        Some((2, high_y, low_y - high_y))
    );

    // 放到高窗顶上，已无更高窗口。
    let high_win_y = high_y - crate::terrain::foot_off_y(1.0);
    w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: Some(Point::new(620, high_win_y)),
        overrides: w.debug_overrides(),
    });
    assert!(matches!(
        w.support(),
        Some(SurfaceId::WindowTop { id: 2, .. })
    ));
    assert_eq!(
        w.request_jump_highest(MonoMs(350)).unwrap_err(),
        crate::behavior::JumpRejectReason::AlreadyHighest
    );
    assert_eq!(
        w.terrain_debug_summary(MonoMs(350)).nearest_unreachable,
        None
    );
}

#[test]
fn ambient_weights_toggle_gates_and_zero_fallback() {
    let mut w = world_on_floor(300);
    let now = MonoMs(500);
    assert_eq!(w.effective_action_weights(now), ActionWeights::DEV_FIXED);

    let mut n = w.needs();
    n.fatigue = 85.0;
    let p = Personality {
        temperament: 95.0,
        affectionate: 10.0,
        curious: 80.0,
    };
    let mut ov = DebugOverrides {
        use_fixed_action_weights: false,
        ..DebugOverrides::default()
    };
    w.apply_debug_patch(DebugPatch {
        needs: n,
        personality: p,
        age_months: f32::NAN,
        pos: None,
        overrides: ov,
    });
    let expected = ActionWeights::from_state(&p, &n, w.age_months(), false);
    assert_eq!(w.base_action_weights(now), expected);

    let pool = w.ambient_pool_debug(now);
    let jump_slot = pool
        .slots
        .iter()
        .find(|s| s.action == AmbientAction::Jump)
        .unwrap();
    assert!(!jump_slot.eligible);
    assert_eq!(jump_slot.reason, "疲劳>75");
    assert_eq!(jump_slot.pct, None);

    let pct_sum: f32 = pool.slots.iter().filter_map(|s| s.pct).sum();
    assert!((pct_sum - 100.0).abs() < 0.05, "pct_sum={pct_sum}");

    // 全零权重时回退到 Idle=100%。
    ov.weight_walk = Some(0.0);
    ov.weight_jump = Some(0.0);
    ov.weight_groom = Some(0.0);
    ov.weight_yawn = Some(0.0);
    ov.weight_idle = Some(0.0);
    w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: None,
        overrides: ov,
    });
    let zero_pool = w.ambient_pool_debug(now);
    for slot in &zero_pool.slots {
        if slot.action == AmbientAction::Idle {
            assert_eq!(slot.pct, Some(100.0));
        } else if slot.eligible {
            assert_eq!(slot.pct, Some(0.0));
        }
    }
}

#[test]
fn debug_trigger_behavior_and_clear_cooldowns() {
    let mut w = world_on_floor(300);
    let orig_nest = w.snapshot().nest;
    let fy = w.pos.y;
    w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: Some(Point::new(900, fy)),
        overrides: w.debug_overrides(),
    });
    assert!(
        w.debug_trigger_behavior(Behavior::Sleep, MonoMs(200))
            .is_ok()
    );
    assert_eq!(w.behavior(), Behavior::Sleep);
    assert_eq!(w.snapshot().nest, orig_nest);

    for b in [
        Behavior::Groom,
        Behavior::Yawn,
        Behavior::Stretch,
        Behavior::Type,
        Behavior::Pounce,
        Behavior::Idle,
    ] {
        assert!(w.debug_trigger_behavior(b, MonoMs(300)).is_ok());
        assert_eq!(w.behavior(), b);
    }

    // 冷却期触发 Groom 后可被 clear_action_cooldowns 清空。
    assert!(
        w.debug_trigger_behavior(Behavior::Groom, MonoMs(1000))
            .is_ok()
    );
    let pool_cd = w.ambient_pool_debug(MonoMs(1100));
    let groom_cd = pool_cd
        .slots
        .iter()
        .find(|s| s.action == AmbientAction::Groom)
        .unwrap();
    assert!(!groom_cd.eligible && groom_cd.reason.starts_with("冷却"));
    w.clear_action_cooldowns();
    let pool_ok = w.ambient_pool_debug(MonoMs(1100));
    let groom_ok = pool_ok
        .slots
        .iter()
        .find(|s| s.action == AmbientAction::Groom)
        .unwrap();
    assert!(groom_ok.eligible);

    // 免打扰拒绝 Watch。
    let _ = w.set_do_not_disturb(true);
    assert!(
        w.debug_trigger_behavior(Behavior::Watch, MonoMs(1200))
            .is_err()
    );
    let _ = w.set_do_not_disturb(false);

    // 物理强制态 Held 拒绝直触。
    let _ = w.handle(Event::DragStart {
        pos: Point::new(950, fy + 100),
    });
    assert_eq!(w.behavior(), Behavior::Held);
    assert!(
        w.debug_trigger_behavior(Behavior::Idle, MonoMs(1300))
            .is_err()
    );
}

#[test]
fn debug_patch_releases_mouse_syncs_cover_and_skips_pos_in_onboard() {
    let mut w = world_on_floor(300);
    let fy = w.pos.y;
    let _ = w.handle(Event::DragStart {
        pos: Point::new(350, fy + 80),
    });
    let _ = w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(150),
    });
    assert_eq!(w.cover_phase(), CoverPhase::Off, "拖拽期间应暂缓捂眼");
    let fx = w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: Some(Point::new(500, fy)),
        overrides: w.debug_overrides(),
    });
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::CaptureMouse { on: false }))
    );
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::MoveWindow { pos } if *pos == Point::new(500, fy)))
    );
    assert_ne!(w.behavior(), Behavior::Held);
    assert_ne!(w.cover_phase(), CoverPhase::Off, "结束拖拽后应立即补捂眼");

    let _ = w.handle(Event::OnboardStart {
        act: OnboardAct::Package,
        replay: true,
        name: "团子".into(),
        now: MonoMs(200),
    });
    let onboard_pos = w.pos;
    let fx = w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: Some(Point::new(10, 10)),
        overrides: w.debug_overrides(),
    });
    assert!(fx.is_empty());
    assert_eq!(w.pos, onboard_pos, "开箱期间不应通过调试补丁瞬移");
}

#[test]
fn edge_walk_keeps_sleep_and_peek_exits_flush_or_cancel_cleanly() {
    let mut w = world_on_floor(0);
    assert!(
        w.debug_trigger_behavior(Behavior::Sleep, MonoMs(150))
            .is_ok()
    );
    assert!(w.request_walk(-1, MonoMs(200)).is_err());
    assert_eq!(w.behavior(), Behavior::Sleep, "贴边走动失败不应误唤醒");

    let tall = make_win(60, Rect::new(600, 100, 320, 920));
    let mut w2 = world_on_floor(470);
    w2.handle(Event::Windows(vec![tall]));
    let mut t = 116u64;
    w2.handle(Event::Tick { now: MonoMs(t) });
    w2.debug_trigger_behavior(Behavior::Peek, MonoMs(t))
        .unwrap();
    let retreat_x = w2.pos.x;
    for _ in 0..40 {
        t += 16;
        w2.handle(Event::Tick { now: MonoMs(t) });
    }
    assert_ne!(w2.pos.x, retreat_x);
    let fx = w2
        .debug_trigger_behavior(Behavior::Idle, MonoMs(t + 16))
        .unwrap();
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::MoveWindow { pos } if pos.x == retreat_x)),
        "调试直触打断探头应立刻返回退回 MoveWindow"
    );

    t += 32;
    w2.debug_trigger_behavior(Behavior::Peek, MonoMs(t))
        .unwrap();
    let _ = w2.handle(Event::OnboardStart {
        act: OnboardAct::Package,
        replay: true,
        name: "团子".into(),
        now: MonoMs(t + 16),
    });
    assert!(w2.window_occluder().is_none(), "开箱启动应清除探头遮挡");
}
