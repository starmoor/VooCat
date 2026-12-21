//! 内核调试覆写、跳跃包络/权重接口、门控诊断、最高窗失败原因与动作直触的单元测试。

mod actions;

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
    let tall_work = Rect::new(0, 0, 1920, 1600);
    let fy = floor_y(&tall_work, &Rect::new(300, 0, WIN_SIZE.x, WIN_SIZE.y));
    let mut w = World::new(Point::new(300, fy), WIN_SIZE, tall_work, 7);
    w.handle(Event::Tick { now: MonoMs(100) });
    let wf_y = w.terrain().work_floor().y;
    // 默认可从地面一跳上 3/4 屏高（例如 1080p 下约 736px），超过 800px（如 900px）才超包络。
    let tall_y = wf_y - 900;
    let win = make_win(11, Rect::new(520, tall_y, 320, 920));
    w.handle(Event::Windows(vec![win]));
    assert_eq!(w.effective_jump_envelope(), JumpEnvelope::DEV_FIXED);
    assert_eq!(
        w.request_jump_highest(MonoMs(200)).unwrap_err(),
        crate::behavior::JumpRejectReason::EnvelopeOut
    );
    let summary = w.terrain_debug_summary(MonoMs(200));
    assert_eq!(summary.nearest_unreachable, Some((11, tall_y, 900)));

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

    // 单项覆写 up_max_y=950 使 900px 窗口可达，撤销后恢复不可达。
    ov.up_max_y = Some(950.0);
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
        pos: Some(Point::new(300, floor_y(&tall_work, &w.rect()))),
        overrides: ov,
    });
    assert_eq!(
        w.request_jump_highest(MonoMs(400)).unwrap_err(),
        crate::behavior::JumpRejectReason::EnvelopeOut
    );
}

#[test]
fn highest_jump_miss_reasons_cover_all_four_cases() {
    let tall_work = Rect::new(0, 0, 1920, 1600);
    let fy = floor_y(&tall_work, &Rect::new(300, 0, WIN_SIZE.x, WIN_SIZE.y));
    let mut w = World::new(Point::new(300, fy), WIN_SIZE, tall_work, 7);
    w.handle(Event::Tick { now: MonoMs(100) });
    let wf_y = w.terrain().work_floor().y;
    let err = w.request_jump_highest(MonoMs(150)).unwrap_err();
    assert_eq!(err, crate::behavior::JumpRejectReason::NoWindow);
    assert_eq!(err.to_string(), "当前没有可跳的窗口");

    let high_y = wf_y - 1050;
    let low_y = wf_y - 120;
    w.handle(Event::Windows(vec![
        make_win(2, Rect::new(560, high_y, 320, 1080)),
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
