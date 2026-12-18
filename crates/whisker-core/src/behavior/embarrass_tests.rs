//! 扑空与高落差落地后的尴尬理毛（`Groom(FacePaw)`）短窗加权与过期测试。

use crate::{
    apps::Category,
    geom::{Point, Rect, floor_y},
    perceive::{Perception, WindowInfo},
    stats::{Needs, Personality},
    terrain::{JumpEnvelope, MAX_JUMP_HOPS, TerrainMap},
    time::MonoMs,
};

use super::{
    ActionPayload, ActionWeights, AmbientAction, Behavior, BehaviorState, Context,
    EMBARRASS_GROOM_BOOST, EMBARRASS_GROOM_WINDOW_MS, GROOM_COOLDOWN_MS, GroomStyle,
    HIGH_DROP_LOGICAL_PX, IDLE_MIN_MS, MicroId, PlanStep, StepFail, WindowPassMode,
};

use super::physical::POUNCE_HIT_RADIUS as HIT_RADIUS;

fn base_ctx<'a>(
    perception: &'a Perception,
    terrain: &'a TerrainMap,
    work: Rect,
    window: Rect,
) -> Context<'a> {
    Context {
        perception,
        needs: Needs::default(),
        personality: Personality::default(),
        age_months: 12.0,
        window,
        work,
        scale: 1.0,
        peers: &[],
        terrain,
        support: Some(terrain.work_floor().id),
        window_terrain: true,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: JumpEnvelope::DEV_FIXED,
        max_jump_hops: MAX_JUMP_HOPS,
        action_weights: ActionWeights::DEV_FIXED,
        use_fixed_action_weights: true,
        window_pass_mode: WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: crate::affect::Affect::default(),
    }
}

fn groom_weight(b: &BehaviorState, now: MonoMs, ctx: &Context) -> f32 {
    b.ambient_pool_status(now, ctx)
        .slots
        .into_iter()
        .find(|s| s.action == AmbientAction::Groom)
        .unwrap()
        .effective_weight
}

#[test]
fn pounce_end_boosts_groom_prefers_facepaw_and_expires() {
    let work = Rect::new(0, 0, 1920, 1040);
    let size = Rect::new(0, 0, 192, 288);
    let fy = floor_y(&work, &size);
    let win = Rect::new(400, fy, 192, 288);
    let terrain = TerrainMap::new(0, work, size, 1.0);
    let perception = Perception::default();
    let ctx = base_ctx(&perception, &terrain, work, win);

    let mut b = BehaviorState::new(Point::new(400, fy), 11);
    let baseline = groom_weight(&b, MonoMs(100), &ctx);
    b.force_behavior_for_test(Behavior::Pounce, MonoMs(100), &ctx);
    assert_eq!(b.current, Behavior::Pounce);

    let mut now = 100u64;
    while b.current == Behavior::Pounce {
        now += 50;
        b.tick(MonoMs(now), 50, &ctx);
    }
    assert_eq!(b.current, Behavior::Idle);
    assert!(b.recent_embarrassed(MonoMs(now)));

    let boosted = groom_weight(&b, MonoMs(now + 100), &ctx);
    assert!(
        (boosted - baseline * EMBARRASS_GROOM_BOOST).abs() < 1e-4,
        "boosted={boosted} baseline={baseline}"
    );
    // 短窗内抽样式一律偏向 FacePaw。
    for _ in 0..20 {
        assert_eq!(
            b.roll_groom_style_at(MonoMs(now + 500)),
            GroomStyle::FacePaw
        );
    }
    // 满 10s 后自动失效，权重恢复基线。
    let expired_at = MonoMs(now + EMBARRASS_GROOM_WINDOW_MS);
    assert!(!b.recent_embarrassed(expired_at));
    assert!((groom_weight(&b, expired_at, &ctx) - baseline).abs() < 1e-4);

    // 真正进入 Groom 后消费标记，不重复加成。
    b.enter_step(
        PlanStep::new(Behavior::Groom, ActionPayload::None, StepFail::Abort),
        MonoMs(now + 200),
        &ctx,
    );
    assert!(matches!(
        b.runner.active.payload,
        ActionPayload::Groom {
            style: GroomStyle::FacePaw
        }
    ));
    assert!(!b.recent_embarrassed(MonoMs(now + 200)));
}

#[test]
fn high_drop_sets_embarrassed_and_low_drop_does_not() {
    let work = Rect::new(0, 0, 1920, 1040);
    let size = Rect::new(0, 0, 192, 288);
    let fy = floor_y(&work, &size);
    let terrain = TerrainMap::new(0, work, size, 1.0);
    let perception = Perception::default();

    let run_drop = |height: i32| -> bool {
        let start_y = fy - height;
        let mut win = Rect::new(400, start_y, 192, 288);
        let mut b = BehaviorState::new(Point::new(400, fy), 3);
        let init_ctx = base_ctx(&perception, &terrain, work, win);
        b.enter_step(
            PlanStep::new(
                Behavior::Drop,
                ActionPayload::Drop {
                    vx: 0.0,
                    vy: 200.0,
                    start_y,
                    from_struggle: false,
                    landing_ms: None,
                    impact: 0.0,
                },
                StepFail::Abort,
            ),
            MonoMs(100),
            &init_ctx,
        );
        let mut now = 100u64;
        for _ in 0..80 {
            now += 20;
            let ctx = base_ctx(&perception, &terrain, work, win);
            let out = b.tick(MonoMs(now), 20, &ctx);
            if let Some(p) = out.move_to {
                win.x = p.x;
                win.y = p.y;
            }
            if out.landed.is_some() {
                break;
            }
        }
        b.recent_embarrassed(MonoMs(now + 200))
    };

    assert!(!run_drop(HIGH_DROP_LOGICAL_PX as i32));
    assert!(run_drop(HIGH_DROP_LOGICAL_PX as i32 + 40));
}

#[test]
fn enter_idle_keeps_normal_wait_when_groom_is_on_cooldown() {
    let work = Rect::new(0, 0, 1920, 1040);
    let size = Rect::new(0, 0, 192, 288);
    let fy = floor_y(&work, &size);
    let mut b = BehaviorState::new(Point::new(400, fy), 5);
    let now = MonoMs(50_000);
    b.current = Behavior::Pounce;
    b.last_embarrassed_at = Some(now);
    b.runner
        .cooldowns
        .set_action_cooldown(Behavior::Groom, now, GROOM_COOLDOWN_MS);
    b.enter_idle(now);
    let wait_cd = b.runner.active.deadline.unwrap().0 - now.0;
    assert!(wait_cd >= IDLE_MIN_MS, "冷却期不应缩短发呆：{wait_cd}");

    let later = MonoMs(now.0 + GROOM_COOLDOWN_MS + 100);
    b.current = Behavior::Pounce;
    b.last_embarrassed_at = Some(later);
    b.enter_idle(later);
    let wait_ready = b.runner.active.deadline.unwrap().0 - later.0;
    assert!(
        (1_000..3_000).contains(&wait_ready),
        "就绪期应缩短：{wait_ready}"
    );
}

fn run_pounce(
    offset: Option<(i32, i32)>,
    scale: f32,
    expired: bool,
    preset_embarrassed: bool,
    setup_p: impl FnOnce(&mut Perception, Rect),
) -> (bool, Option<MonoMs>, Option<MicroId>) {
    let work = Rect::new(0, 0, 1920, 1040);
    let size = Rect::new(0, 0, (192.0 * scale) as i32, (288.0 * scale) as i32);
    let fy = floor_y(&work, &size);
    let mut win = Rect::new(400, fy, size.w, size.h);
    let terrain = TerrainMap::new(0, work, size, scale);
    let mut p = Perception::default();
    setup_p(&mut p, work);
    let mut b = BehaviorState::new(Point::new(400, fy), 17);
    let mut init = base_ctx(&p, &terrain, work, win);
    init.scale = scale;
    b.force_behavior_for_test(Behavior::Pounce, MonoMs(100), &init);
    if preset_embarrassed {
        b.last_embarrassed_at = Some(MonoMs(50));
    }
    let mut now = 100u64;
    while b.current == Behavior::Pounce {
        let dt = if expired { 10_000 } else { 50 };
        now += dt;
        p.cursor =
            offset.map(|(dx, dy)| Point::new(win.x + win.w / 2 + dx, win.y + win.h / 2 + dy));
        let mut ctx = base_ctx(&p, &terrain, work, win);
        ctx.scale = scale;
        let out = b.tick(MonoMs(now), dt, &ctx);
        if let Some(pos) = out.move_to {
            win.x = pos.x;
            win.y = pos.y;
        }
    }
    assert_eq!(b.current, Behavior::Idle);
    (
        b.recent_embarrassed(MonoMs(now)),
        b.last_embarrassed_at,
        b.micros.detail_slot.map(|m| m.id),
    )
}

#[test]
fn pounce_hit_clears_embarrassed_and_skips_head_tilt() {
    let r1 = HIT_RADIUS as i32;
    let r15 = (HIT_RADIUS * 1.5) as i32;
    for (offset, scale, expired) in [
        (Some((r1, 0)), 1.0, false),
        (Some((r15 - 2, 0)), 1.5, false),
        (Some((r1, 0)), 1.0, true),
    ] {
        let (emb, ts, micro) = run_pounce(offset, scale, expired, true, |_, _| {});
        assert!(!emb && ts.is_none(), "scale={scale} expired={expired}");
        assert_ne!(micro, Some(MicroId::HeadTilt));
    }
}

#[test]
fn pounce_miss_sets_embarrassed_and_triggers_head_tilt() {
    let r1 = HIT_RADIUS as i32;
    let r15 = (HIT_RADIUS * 1.5) as i32;
    for (offset, scale, expired) in [
        (Some((r1 + 1, 0)), 1.0, false),
        (Some((r15 + 1, 0)), 1.5, false),
        (None, 1.0, false),
        (Some((r1 + 1, 0)), 1.0, true),
        (None, 1.0, true),
    ] {
        let (emb, _, micro) = run_pounce(offset, scale, expired, false, |_, _| {});
        assert!(emb, "offset={offset:?} scale={scale} expired={expired}");
        assert_eq!(micro, Some(MicroId::HeadTilt));
    }
}

#[test]
fn pounce_miss_suppresses_head_tilt_when_fullscreen_or_password() {
    let (emb_fs, _, micro_fs) = run_pounce(None, 1.0, false, false, |p, work| {
        p.windows.push(WindowInfo {
            id: 1,
            pid: 1,
            rect: work,
            title: String::new(),
            app: String::new(),
            category: Category::Other,
            minimized: false,
            fullscreen: true,
        });
    });
    assert!(emb_fs);
    assert_ne!(micro_fs, Some(MicroId::HeadTilt));

    let (emb_pw, _, micro_pw) = run_pounce(None, 1.0, false, false, |p, _| p.password_focus = true);
    assert!(emb_pw);
    assert_ne!(micro_pw, Some(MicroId::HeadTilt));
}
