//! 非全屏阅读与影音焦点下低打扰权重调制及自主敲键盘抑制单元测试。

use std::sync::LazyLock;

use crate::{
    affect::Affect,
    apps::{AppInfo, Category},
    behavior::{ActionWeights, AmbientAction, USE_FIXED_DEV_WEIGHTS, WindowPassMode},
    geom::{Point, Rect},
    perceive::{Perception, WindowInfo},
    stats::{Needs, Personality},
    terrain::{JumpEnvelope, MAX_JUMP_HOPS, TerrainMap},
    time::UnixMs,
};

use super::{
    Behavior, BehaviorState, Context, MonoMs, TYPE_MIN_ACTIVE_MS, WanderFrequency, ambient,
};

static TEST_TERRAIN: LazyLock<TerrainMap> = LazyLock::new(|| {
    TerrainMap::new(
        0,
        Rect::new(0, 0, 1920, 1040),
        Rect::new(0, 0, 192, 288),
        1.0,
    )
});

fn perception_with_focus(category: Option<Category>, fullscreen: bool) -> Perception {
    let mut p = Perception::new();
    if let Some(cat) = category {
        let mut signals = Vec::new();
        p.focus_changed(
            &AppInfo {
                name: "App".into(),
                category: cat,
            },
            "Title",
            UnixMs(1_000),
            &mut signals,
        );
        if fullscreen {
            p.snapshot_windows(vec![WindowInfo {
                id: 1,
                pid: 1,
                rect: Rect::new(0, 0, 1920, 1080),
                title: "Title".into(),
                app: "App".into(),
                category: cat,
                minimized: false,
                fullscreen: true,
            }]);
        }
    }
    p
}

fn make_ctx<'a>(perception: &'a Perception) -> Context<'a> {
    Context {
        perception,
        needs: Needs {
            hunger: 30.0,
            thirst: 25.0,
            fatigue: 20.0,
            weight: 30.0,
            happiness: 50.0,
            ..Needs::default()
        },
        personality: Personality::default(),
        age_months: 12.0,
        window: Rect::new(500, 752, 192, 288),
        work: Rect::new(0, 0, 1920, 1040),
        scale: 1.0,
        peers: &[],
        terrain: &TEST_TERRAIN,
        support: None,
        window_terrain: true,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: JumpEnvelope::DEV_FIXED,
        max_jump_hops: MAX_JUMP_HOPS,
        action_weights: ActionWeights::DEV_FIXED,
        use_fixed_action_weights: USE_FIXED_DEV_WEIGHTS,
        window_pass_mode: WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: Affect::default(),
    }
}

#[test]
fn passive_focus_and_ambient_factors_cover_all_categories() {
    for cat in [Category::Reading, Category::Media] {
        let p = perception_with_focus(Some(cat), false);
        let c = make_ctx(&p);
        assert!(ambient::is_passive_focus(&c), "{cat:?} 应判定为被动焦点");
        assert_eq!(ambient::focus_ambient_factor(&c, AmbientAction::Walk), 0.50);
        assert_eq!(ambient::focus_ambient_factor(&c, AmbientAction::Jump), 0.40);
        for kept in [
            AmbientAction::Groom,
            AmbientAction::Yawn,
            AmbientAction::Idle,
        ] {
            assert_eq!(
                ambient::focus_ambient_factor(&c, kept),
                1.0,
                "{cat:?} 下 {kept:?} 因子应保持 1.0"
            );
        }

        // 全屏场景交由 AmbientPolicy::Quiet 硬抑制，不归入非全屏被动焦点折扣。
        let p_fs = perception_with_focus(Some(cat), true);
        let c_fs = make_ctx(&p_fs);
        assert!(!ambient::is_passive_focus(&c_fs));
        assert_eq!(
            ambient::focus_ambient_factor(&c_fs, AmbientAction::Walk),
            1.0
        );
    }

    for cat in [
        None,
        Some(Category::Work),
        Some(Category::Browser),
        Some(Category::Comms),
        Some(Category::Game),
        Some(Category::System),
        Some(Category::Other),
    ] {
        let p = perception_with_focus(cat, false);
        let c = make_ctx(&p);
        assert!(!ambient::is_passive_focus(&c), "{cat:?} 不应判定为被动焦点");
        for action in AmbientAction::ALL {
            assert_eq!(
                ambient::focus_ambient_factor(&c, action),
                1.0,
                "{cat:?} 下 {action:?} 因子应保持 1.0"
            );
        }
    }
}

#[test]
fn passive_focus_suppresses_autonomous_type_until_returning_to_work() {
    let now = MonoMs(10_000);
    for cat in [Category::Reading, Category::Media] {
        let p = perception_with_focus(Some(cat), false);
        let c = make_ctx(&p);
        let mut b = BehaviorState::new(Point::new(500, 752), 7);
        b.active_ms = TYPE_MIN_ACTIVE_MS;
        b.select_next(now, &c, true);
        assert_ne!(b.current, Behavior::Type, "{cat:?} 下不应自主触发敲键盘");

        // 切回 Work 后，在活跃时长与冷却满足时恢复自主触发。
        let p_work = perception_with_focus(Some(Category::Work), false);
        let c_work = make_ctx(&p_work);
        b.current = Behavior::Idle;
        b.active_ms = TYPE_MIN_ACTIVE_MS;
        b.select_next(MonoMs(11_000), &c_work, true);
        assert_eq!(
            b.current,
            Behavior::Type,
            "从 {cat:?} 切回 Work 后应正常自主触发敲键盘"
        );
    }
}

#[test]
fn external_type_still_triggers_during_passive_focus() {
    assert!(Behavior::Type.spec().external_allowed);
    let now = MonoMs(10_000);
    for cat in [Category::Reading, Category::Media] {
        let p = perception_with_focus(Some(cat), false);
        let c = make_ctx(&p);
        let mut b = BehaviorState::new(Point::new(500, 752), 11);
        b.submit_external(Behavior::Type, now, &c);
        assert_eq!(
            b.current,
            Behavior::Type,
            "{cat:?} 下显式外部 Type 仍应触发"
        );
    }
}

#[test]
fn roll_ambient_lowers_walk_frequency_under_passive_focus() {
    let count_walks = |cat: Category| -> usize {
        let p = perception_with_focus(Some(cat), false);
        let mut c = make_ctx(&p);
        c.action_weights = ActionWeights {
            walk: 1.0,
            jump: 0.0,
            groom: 0.0,
            yawn: 0.0,
            idle: 1.0,
        };
        let mut walks = 0usize;
        for seed in 1..=1000u64 {
            let mut b = BehaviorState::new(Point::new(500, 752), seed);
            b.set_wander(WanderFrequency::Normal);
            b.roll_ambient(MonoMs(10_000), &c, false, true);
            if b.current == Behavior::Walk {
                walks += 1;
            }
        }
        walks
    };

    let work_walks = count_walks(Category::Work);
    let reading_walks = count_walks(Category::Reading);
    let media_walks = count_walks(Category::Media);
    assert!(
        reading_walks < work_walks && media_walks < work_walks,
        "work={work_walks}, reading={reading_walks}, media={media_walks}"
    );
}

#[test]
fn ambient_pool_status_matches_focus_factor_and_fullscreen_quiet() {
    let work = Rect::new(0, 0, 1920, 1040);
    let win = Rect::new(500, 752, 192, 288);
    let shelf = WindowInfo {
        id: 101,
        pid: 1001,
        rect: Rect::new(760, 860, 420, 160),
        title: "Doc".into(),
        app: "Reader".into(),
        category: Category::Reading,
        minimized: false,
        fullscreen: false,
    };
    let mut terrain = TerrainMap::default();
    terrain.rebuild(0, work, win, 1.0, &[shelf], MonoMs(0));
    let mut state = BehaviorState::new(Point::new(500, 752), 19);
    state.set_wander(WanderFrequency::Normal);
    state.force_wander_due();
    let now = MonoMs(60_000);

    let pool_of = |cat: Option<Category>, fullscreen: bool| {
        let p = perception_with_focus(cat, fullscreen);
        let mut c = make_ctx(&p);
        c.terrain = &terrain;
        c.support = Some(terrain.work_floor().id);
        state.ambient_pool_status(now, &c)
    };
    let slot = |pool: &crate::behavior::AmbientPoolDebug, action: AmbientAction| {
        pool.slots
            .iter()
            .find(|s| s.action == action)
            .cloned()
            .unwrap()
    };

    let base = pool_of(Some(Category::Work), false);
    assert!(slot(&base, AmbientAction::Walk).eligible);
    assert!(slot(&base, AmbientAction::Jump).eligible);
    let no_focus = pool_of(None, false);
    for action in AmbientAction::ALL {
        assert_eq!(
            slot(&no_focus, action).effective_weight,
            slot(&base, action).effective_weight,
            "无前台窗与 Work 基准权重应一致：{action:?}"
        );
    }

    for cat in [Category::Reading, Category::Media] {
        let pool = pool_of(Some(cat), false);
        let walk = slot(&pool, AmbientAction::Walk);
        let jump = slot(&pool, AmbientAction::Jump);
        assert!(
            (walk.effective_weight - slot(&base, AmbientAction::Walk).effective_weight * 0.50)
                .abs()
                < 1e-6
        );
        assert!(
            (jump.effective_weight - slot(&base, AmbientAction::Jump).effective_weight * 0.40)
                .abs()
                < 1e-6
        );
        for kept in [
            AmbientAction::Groom,
            AmbientAction::Yawn,
            AmbientAction::Idle,
        ] {
            assert_eq!(
                slot(&pool, kept).effective_weight,
                slot(&base, kept).effective_weight
            );
        }
        let pct_sum: f32 = pool.slots.iter().filter_map(|s| s.pct).sum();
        assert!((pct_sum - 100.0).abs() < 1e-3, "{cat:?} pct_sum={pct_sum}");
    }

    let fs = pool_of(Some(Category::Reading), true);
    for blocked in [AmbientAction::Walk, AmbientAction::Jump] {
        let s = slot(&fs, blocked);
        assert!(!s.eligible && s.effective_weight == 0.0 && s.pct.is_none());
        assert_eq!(s.reason, "全屏安静");
    }
}
