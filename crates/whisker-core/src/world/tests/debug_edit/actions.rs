//! 调试权重覆写、直触行为、鼠标释放/捂眼同步与边缘走动/探头打断测试。

use super::*;

#[test]
fn ambient_weights_toggle_gates_and_zero_fallback() {
    let mut w = world_on_floor(300);
    let now = MonoMs(500);
    assert!(!w.debug_overrides().use_fixed_action_weights);
    assert_eq!(
        w.base_action_weights(now),
        ActionWeights::from_state(&w.personality(), &w.needs(), w.age_months(), false)
    );

    // 显式开启调试固定权重开关后应严格回落到 DEV_FIXED。
    w.apply_debug_patch(DebugPatch {
        needs: w.needs(),
        personality: w.personality(),
        age_months: f32::NAN,
        pos: None,
        overrides: DebugOverrides {
            use_fixed_action_weights: true,
            ..DebugOverrides::default()
        },
    });
    assert_eq!(w.effective_action_weights(now), ActionWeights::DEV_FIXED);

    let mut n = w.needs();
    n.fatigue = 85.0;
    let p = Personality {
        temperament: 95.0,
        affectionate: 10.0,
        curious: 80.0,
        ..Personality::default()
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
