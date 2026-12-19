//! 被动焦点与全屏安静下 `ambient_pool_status` 权重折扣与原因标签回归测试。

use crate::{
    apps::Category,
    behavior::AmbientAction,
    geom::{Point, Rect},
    perceive::WindowInfo,
    terrain::TerrainMap,
};

use super::{BehaviorState, MonoMs, WanderFrequency, make_ctx, perception_with_focus};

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
