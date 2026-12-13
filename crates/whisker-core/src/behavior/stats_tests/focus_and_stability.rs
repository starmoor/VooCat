//! 行为统计的长时防 ping-pong 抖动与安静聚焦/番茄钟零打扰回归测试。

use crate::{
    geom::{Point, Rect},
    perceive::{Perception, Presence, WindowInfo},
    stats::{Needs, Personality},
    terrain::TerrainMap,
    time::MonoMs,
};

use super::*;

#[test]
fn long_run_anti_ping_pong_bounded_switch_rate() {
    let work = test_work();
    let mut win = test_window(860, 752);
    let windows = vec![
        WindowInfo {
            id: 101,
            pid: 1001,
            rect: Rect::new(260, 560, 460, 420),
            app: String::new(),
            title: String::new(),
            minimized: false,
            fullscreen: false,
            category: crate::apps::Category::Work,
        },
        WindowInfo {
            id: 102,
            pid: 1002,
            rect: Rect::new(1120, 520, 520, 460),
            app: String::new(),
            title: String::new(),
            minimized: false,
            fullscreen: false,
            category: crate::apps::Category::Comms,
        },
    ];
    let mut terrain = TerrainMap::default();
    terrain.rebuild(0, work, win, 1.0, &windows, MonoMs(0));
    let mut perception = Perception::default();
    perception.presence = Presence::Active;
    perception.activity = 0.45;
    perception.input_available = true;
    perception.windows = windows;

    let mut state = BehaviorState::new(Point::new(win.x, win.y), 0x55AA_9911);
    state.set_wander(WanderFrequency::Normal);
    state.reset_stats();

    // 模拟 4 小时并按每分钟滑窗检查最大状态切换次数，拦截 A<->B 高频 ping-pong 抖动。
    const HOURS: u64 = 4;
    const DT_MS: u64 = 250;
    const TICKS_PER_MIN: u64 = 60_000 / DT_MS;
    const MINUTES: u64 = HOURS * 60;
    let mut now = MonoMs(1_000);
    let mut max_switches_per_min = 0u64;
    let mut prev_switches = 0u64;

    for _min in 0..MINUTES {
        for _ in 0..TICKS_PER_MIN {
            now = MonoMs(now.0 + DT_MS);
            let ctx = make_ctx(
                &perception,
                &terrain,
                win,
                Needs::default(),
                Personality::default(),
                false,
            );
            let out = state.tick(now, DT_MS, &ctx);
            if let Some(pt) = out.move_to {
                win.x = pt.x;
                win.y = pt.y;
            }
        }
        let cur_switches = state.stats_snapshot().transition_count();
        let delta = cur_switches.saturating_sub(prev_switches);
        max_switches_per_min = max_switches_per_min.max(delta);
        prev_switches = cur_switches;
    }

    let snap = state.stats_snapshot();
    let avg_switches_per_min = snap.transition_count() as f64 / MINUTES as f64;
    assert!(
        snap.transition_count() > 0,
        "4 小时正常交互不应完全卡死在单一状态"
    );
    assert!(
        avg_switches_per_min <= 10.0,
        "单位时间平均状态切换过高：{avg_switches_per_min:.2}/min"
    );
    assert!(
        max_switches_per_min <= 24,
        "单分钟最大状态切换 {max_switches_per_min} 次，疑似 ping-pong 抖动"
    );
}

#[test]
fn quiet_focus_and_pomodoro_suppresses_distracting_behaviors_and_flavors() {
    let work = test_work();
    let mut win = test_window(900, 752);
    let mut terrain = TerrainMap::default();
    terrain.rebuild(0, work, win, 1.0, &[], MonoMs(0));

    // 模拟番茄钟安静专注：高活跃度、鼠标晃动，但 do_not_disturb = true 且 dnd_span = None。
    let mut perception = Perception::default();
    perception.presence = Presence::Active;
    perception.activity = 0.9;
    perception.input_available = true;
    perception.cursor = Some(Point::new(960, 820));
    perception.cursor_speed = 600.0;

    let mut state = BehaviorState::new(Point::new(win.x, win.y), 0xCAFE_BABE);
    state.set_wander(WanderFrequency::Normal);
    state.reset_stats();

    // 模拟 3 小时（10,800 秒，每拍 250ms，共 43,200 拍）。
    const HOURS: u64 = 3;
    const DT_MS: u64 = 250;
    const TICKS: u64 = HOURS * 3600 * 1000 / DT_MS;
    let mut now = MonoMs(1_000);
    let needs = Needs {
        fatigue: 0.15,
        ..Needs::default()
    };

    for _ in 0..TICKS {
        now = MonoMs(now.0 + DT_MS);
        let ctx = make_ctx(
            &perception,
            &terrain,
            win,
            needs,
            Personality::default(),
            true,
        );
        let out = state.tick(now, DT_MS, &ctx);
        if let Some(pt) = out.move_to {
            win.x = pt.x;
            win.y = pt.y;
        }
        if let Some(cue) = state.take_flavor_cue() {
            let _ = state.try_flavor(cue, now, Presence::Active, true);
        }
    }

    let snap = state.stats_snapshot();
    // 安静聚焦 / 番茄钟免打扰下，所有自主打扰行为与风味台词必须严格归零。
    // 注：`Behavior::Type` 属于非全屏打字伴随动作，仅受全屏 `AmbientPolicy::Quiet` 抑制。
    for forbidden in [
        Behavior::Walk,
        Behavior::Watch,
        Behavior::ChaseCursor,
        Behavior::ChasePeer,
        Behavior::Pounce,
        Behavior::Jump,
        Behavior::Peek,
        Behavior::Greet,
        Behavior::Nuzzle,
    ] {
        assert_eq!(
            snap.behavior_count(forbidden),
            0,
            "安静专注模式下不应触发自主打扰行为 {forbidden:?}"
        );
    }
    assert_eq!(
        snap.total_flavor_hits(),
        0,
        "安静专注模式下 Flavor 命中必须严格为 0"
    );
    // 另测全屏安静模式（`AmbientPolicy::Quiet`）：非安静微动作与 `Type` 必须严格归零。
    let mut fs_perception = Perception::default();
    fs_perception.presence = Presence::Active;
    fs_perception.activity = 0.9;
    fs_perception.input_available = true;
    fs_perception.windows = vec![WindowInfo {
        id: 999,
        pid: 999,
        rect: work,
        app: String::new(),
        title: String::new(),
        minimized: false,
        fullscreen: true,
        category: crate::apps::Category::Work,
    }];
    let mut fs_state = BehaviorState::new(Point::new(win.x, win.y), 0xDEAD_BEEF);
    fs_state.set_wander(WanderFrequency::Normal);
    fs_state.reset_stats();
    let mut fs_now = MonoMs(1_000);
    for _ in 0..(3600 * 1000 / DT_MS) {
        fs_now = MonoMs(fs_now.0 + DT_MS);
        let ctx = make_ctx(
            &fs_perception,
            &terrain,
            win,
            needs,
            Personality::default(),
            true,
        );
        let _ = fs_state.tick(fs_now, DT_MS, &ctx);
    }
    let fs_snap = fs_state.stats_snapshot();
    assert_eq!(
        fs_snap.behavior_count(Behavior::Type),
        0,
        "全屏安静模式下不应触发 Type"
    );
    for quiet_forbidden_micro in MicroId::ALL
        .into_iter()
        .filter(|id| !id.spec().allow_in_quiet)
    {
        assert_eq!(
            fs_snap.micro_count(quiet_forbidden_micro),
            0,
            "全屏安静模式下不应触发非安静微动作 {quiet_forbidden_micro:?}"
        );
    }
}
