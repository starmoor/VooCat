//! 可拨动桌面毛线球物理状态机（ID-49）与多猫近距离社交互动（Sniff/PlayChase/CuddleNap）的确定性单元测试。

use crate::{
    apps::Category,
    behavior::Behavior,
    event::{Event, PeekBoxCommand, PeerAction, PeerCat, TreatKind, YarnCommand},
    geom::{Point, Rect},
    onboard::OnboardAct,
    perceive::WindowInfo,
    pomodoro::{PomodoroCommand, PomodoroConfig},
    time::MonoMs,
    world::{World, YARN_IDLE_TIMEOUT_MS, YARN_MAX_BATS},
};

const SOCIAL_RANGE_PX: f32 = 260.0;
const SOCIAL_COOLDOWN_MS: u64 = 120_000;

fn test_world(x: i32) -> World {
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Point::new(220, 220);
    let pos = Point::new(x, 1080 - 220);
    let mut w = World::new(pos, size, work, 2026_0940);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 88,
        pid: 888,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

fn make_peer(id: &str, head_x: i32, head_y: i32, sleeping: bool) -> PeerCat {
    PeerCat {
        id: id.to_string(),
        pos: Point::new(head_x - 110, head_y - 110),
        head: Point::new(head_x, head_y),
        facing_left: false,
        sleeping,
    }
}

#[test]
fn yarn_ball_spawns_rolls_with_friction_bounces_off_edge_and_stops_on_idle_timeout() {
    let mut w = test_world(1600);
    assert!(w.yarn_visual_state().is_none());

    w.handle(Event::YarnBall(YarnCommand::Spawn));
    let s0 = w.yarn_visual_state().expect("生成后应返回只读视觉状态");
    assert!(s0.active);
    assert!(s0.vx.abs() > 0.0);

    // 向右高速拨动，验证位置移动、滚转角增加、摩擦减速与右边界反弹。
    w.handle(Event::YarnBall(YarnCommand::Flick { vx: 580.0 }));
    let mut t = 1_000u64;
    let mut saw_bounce = false;
    let mut max_spin = 0.0f32;
    let mut prev_vx_mag = 580.0f32;
    let mut saw_decel = false;

    for _ in 0..40 {
        t += 50;
        w.handle(Event::Tick { now: MonoMs(t) });
        if let Some(s) = w.yarn_visual_state() {
            max_spin = max_spin.max(s.spin_rad.abs());
            if s.bounce_count > 0 {
                saw_bounce = true;
            }
            if !saw_bounce && s.vx.abs() < prev_vx_mag - 1.0 {
                saw_decel = true;
            }
            prev_vx_mag = s.vx.abs();
        }
    }
    assert!(saw_decel, "地面滚动应受摩擦减速");
    assert!(saw_bounce, "高速拨向工作区右边界时应发生反弹");
    assert!(max_spin > 1.0, "滚动期间累计滚转角应随位移增长");

    // 把球停在远离猫处并等待静止超时，验证自然收起。
    let mut w_idle = test_world(100);
    w_idle.handle(Event::YarnBall(YarnCommand::Spawn));
    // 把球高速拨到最右侧，等它自然停住后超过 YARN_IDLE_TIMEOUT_MS。
    w_idle.handle(Event::YarnBall(YarnCommand::Flick { vx: 40.0 }));
    let mut ti = 1_000u64;
    // 禁用走动以免猫追过去拍球，专测静止超时收起。
    w_idle.set_wander(crate::behavior::WanderFrequency::Off);
    // 手动把球挪远到 1400 处测试纯摩擦停止与超时收起。
    w_idle.handle(Event::YarnBall(YarnCommand::Flick { vx: 600.0 }));
    for _ in 0..400 {
        ti += 100;
        w_idle.handle(Event::Tick { now: MonoMs(ti) });
        if !w_idle.yarn_active() {
            break;
        }
    }
    assert!(
        !w_idle.yarn_active(),
        "静止超过 {YARN_IDLE_TIMEOUT_MS}ms 或玩满回合后应自动收起"
    );
}

#[test]
fn yarn_ball_cat_chases_and_bats_to_reaccelerate_and_finishes_with_joy() {
    let mut w = test_world(800);
    let before_happy = w.needs().happiness;

    w.handle(Event::YarnBall(YarnCommand::Spawn));
    let mut t = 1_000u64;
    let mut max_bats = 0u8;
    for _ in 0..450 {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
        if let Some(s) = w.yarn_visual_state() {
            max_bats = max_bats.max(s.bat_count);
        } else {
            break;
        }
    }
    assert!(max_bats >= 1, "猫应追近并至少伸爪拍击毛线球 1 次");
    assert!(
        !w.yarn_active() || max_bats >= YARN_MAX_BATS,
        "玩够回合或超时后毛线球应收尾"
    );
    if !w.yarn_active() {
        assert!(
            w.needs().happiness > before_happy,
            "玩球收尾应给予开心/玩耍反馈"
        );
    }
}

#[test]
fn yarn_ball_respects_safety_gates_and_mutual_exclusion() {
    // 1. 全屏应用安全退出。
    let mut w = test_world(900);
    w.handle(Event::YarnBall(YarnCommand::Spawn));
    assert!(w.yarn_active());
    w.handle(Event::Windows(vec![fullscreen_window()]));
    assert!(!w.yarn_active());
    assert!(w.handle(Event::YarnBall(YarnCommand::Spawn)).is_empty());
    assert!(!w.yarn_active());

    // 2. 密码框聚焦安全退出并拒绝生成。
    let mut w = test_world(900);
    w.handle(Event::YarnBall(YarnCommand::Spawn));
    assert!(w.yarn_active());
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(2_000),
    });
    assert!(!w.yarn_active());
    assert!(w.handle(Event::YarnBall(YarnCommand::Spawn)).is_empty());

    // 3. 免打扰安全退出并拒绝生成。
    let mut w = test_world(900);
    w.handle(Event::YarnBall(YarnCommand::Spawn));
    assert!(w.yarn_active());
    w.set_do_not_disturb(true);
    assert!(!w.yarn_active());
    assert!(w.handle(Event::YarnBall(YarnCommand::Spawn)).is_empty());

    // 4. 与激光逗猫、钻纸箱、投喂零食、开箱、退场严格互斥。
    let mut w = test_world(900);
    w.handle(Event::YarnBall(YarnCommand::Spawn));
    w.handle(Event::LaserMode(true));
    assert!(w.laser_active());
    assert!(!w.yarn_active());
    assert!(w.handle(Event::YarnBall(YarnCommand::Spawn)).is_empty());

    let mut w = test_world(900);
    w.handle(Event::YarnBall(YarnCommand::Spawn));
    w.handle(Event::PeekBox(PeekBoxCommand::Start));
    assert!(w.peek_box_active());
    assert!(!w.yarn_active());
    assert!(w.handle(Event::YarnBall(YarnCommand::Spawn)).is_empty());

    let mut w = test_world(900);
    w.handle(Event::YarnBall(YarnCommand::Spawn));
    w.handle(Event::FeedTreat(TreatKind::Fish));
    assert!(w.treat_active());
    assert!(!w.yarn_active());

    let mut w = test_world(900);
    w.handle(Event::OnboardStart {
        act: OnboardAct::Package,
        replay: true,
        name: "团子".into(),
        now: MonoMs(2_000),
    });
    assert!(w.handle(Event::YarnBall(YarnCommand::Spawn)).is_empty());

    let mut w = test_world(900);
    w.handle(Event::RequestQuit {
        reason: "bye".into(),
        now: MonoMs(2_000),
    });
    assert!(w.handle(Event::YarnBall(YarnCommand::Spawn)).is_empty());
}

#[test]
fn multi_cat_close_social_triggers_sniff_play_chase_and_cuddle_nap_within_range() {
    for (action, expected_behavior, peer_sleeping) in [
        (PeerAction::Sniff, Behavior::Nuzzle, false),
        (PeerAction::PlayChase, Behavior::ChasePeer, false),
        (PeerAction::CuddleNap, Behavior::Sleep, true),
    ] {
        let mut w = test_world(600);
        let me_center_x = w.pos.x + w.size.x / 2;
        let me_center_y = w.pos.y + w.size.y / 2;

        // 1. 超出近距门控（SOCIAL_RANGE_PX = 260px，放 360px 处）不应进入近距社交队列或触发冷却。
        w.handle(Event::Peers(vec![make_peer(
            "cat-far",
            me_center_x + SOCIAL_RANGE_PX as i32 + 100,
            me_center_y,
            peer_sleeping,
        )]));
        let t0 = MonoMs(5_000);
        w.handle(Event::PeerAction {
            id: "cat-far".into(),
            action,
            now: t0,
        });
        for step in (100..=3_000).step_by(100) {
            let now = MonoMs(t0.0 + step);
            w.handle(Event::Tick { now });
            assert!(
                w.behavior.contagion_pending().is_none() && !w.behavior.social_in_cooldown(now),
                "超出近距门控不应通过近距社交触发 {action:?}"
            );
        }

        // 2. 进入 255px 近距内（<= SOCIAL_RANGE_PX）应触发对应社交动作并进入独立社交冷却。
        let t1 = MonoMs(12_000);
        w.with_behavior(|b, ctx| b.force_behavior_for_test(Behavior::Idle, t1, ctx));
        let cx_now = w.pos.x + w.size.x / 2;
        let cy_now = w.pos.y + w.size.y / 2;
        w.handle(Event::Peers(vec![make_peer(
            "cat-near",
            cx_now + 255,
            cy_now,
            peer_sleeping,
        )]));
        w.handle(Event::PeerAction {
            id: "cat-near".into(),
            action,
            now: t1,
        });
        let mut triggered_at = None;
        for step in (50..=7_500).step_by(50) {
            let now = MonoMs(t1.0 + step);
            w.handle(Event::Tick { now });
            if w.behavior.social_in_cooldown(now)
                && (w.behavior() == expected_behavior
                    || (action == PeerAction::PlayChase && w.behavior() == Behavior::Nuzzle))
            {
                triggered_at = Some(now);
                break;
            }
        }
        let fired = triggered_at.unwrap_or_else(|| {
            panic!(
                "近距同伴应触发 {action:?}->{expected_behavior:?}，当前行为 {:?}，pending={:?}，cooldown={}",
                w.behavior(),
                w.behavior.contagion_pending(),
                w.behavior.social_in_cooldown(MonoMs(t1.0 + 7_500))
            )
        });

        // 3. 独立社交冷却（120s）内再次收到同类社交信号不应连锁死循环。
        let t_cool = MonoMs(fired.0 + 10_000);
        w.with_behavior(|b, ctx| b.force_behavior_for_test(Behavior::Idle, t_cool, ctx));
        w.handle(Event::PeerAction {
            id: "cat-near".into(),
            action: PeerAction::Sniff,
            now: t_cool,
        });
        for step in (100..=2_800).step_by(200) {
            let now = MonoMs(t_cool.0 + step);
            w.handle(Event::Tick { now });
            assert!(
                w.behavior.contagion_pending().is_none(),
                "独立社交冷却 {SOCIAL_COOLDOWN_MS}ms 内不应再次入队触发"
            );
        }
    }
}

#[test]
fn multi_cat_close_social_respects_privacy_dnd_and_pomodoro_quiet_focus() {
    let run_suppressed = |setup: fn(&mut World)| {
        let mut w = test_world(600);
        let cx = w.pos.x + w.size.x / 2;
        let cy = w.pos.y + w.size.y / 2;
        w.handle(Event::Peers(vec![make_peer("cat-b", cx + 160, cy, false)]));
        setup(&mut w);
        let t0 = MonoMs(5_000);
        w.handle(Event::PeerAction {
            id: "cat-b".into(),
            action: PeerAction::Sniff,
            now: t0,
        });
        for step in (100..=3_000).step_by(100) {
            w.handle(Event::Tick {
                now: MonoMs(t0.0 + step),
            });
            assert_ne!(
                w.behavior(),
                Behavior::Nuzzle,
                "静默门控期间不得触发近距社交"
            );
        }
    };

    // 1. 免打扰
    run_suppressed(|w| {
        w.set_do_not_disturb(true);
    });
    // 2. 密码框聚焦
    run_suppressed(|w| {
        w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(4_000),
        });
    });
    // 3. 番茄钟静默专注
    run_suppressed(|w| {
        w.handle(Event::Pomodoro(PomodoroCommand::Start(
            PomodoroConfig::new(25, 5),
        )));
    });
}

#[test]
fn yarn_ball_turn_deadzone_and_cooldown_prevents_rapid_flip_flop() {
    let mut w = test_world(800);
    w.handle(Event::YarnBall(YarnCommand::Spawn));
    let mut t = 1_000u64;
    let mut flips = 0u32;
    let mut prev_facing = w.pose(MonoMs(t)).flip;
    // 以 16ms/帧推进 1.5s，即便毛线球在窗口内来回弹跳，转身冷却也应避免高频左右翻卡片。
    for _ in 0..90 {
        t += 16;
        w.handle(Event::Tick { now: MonoMs(t) });
        let cur = w.pose(MonoMs(t)).flip;
        if cur != prev_facing {
            flips += 1;
            prev_facing = cur;
        }
    }
    assert!(
        flips <= 3,
        "1.5 秒内转身次数过多（{flips} 次），毛线球来回滚动不应触发高频卡片翻转"
    );
}
