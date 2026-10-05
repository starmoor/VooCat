//! 行为层：决定猫此刻在做什么、往哪走、摆什么姿势的单元测试。
use super::*;
use crate::{
    perceive::Perception,
    stats::{Needs, Personality},
    terrain::JumpEnvelope,
};

#[cfg(test)]
mod cases {
    use std::sync::LazyLock;

    use super::*;
    use crate::{perceive::Presence, terrain::TerrainMap};

    static TEST_TERRAIN: LazyLock<TerrainMap> = LazyLock::new(|| {
        TerrainMap::new(
            0,
            Rect::new(0, 0, 1920, 1040),
            Rect::new(0, 0, 192, 288),
            1.0,
        )
    });

    fn ctx<'a>(perception: &'a Perception, window: Rect) -> Context<'a> {
        Context {
            perception,
            needs: Needs {
                hunger: 30.0,
                thirst: 25.0,
                fatigue: 20.0,
                weight: 30.0,
                happiness: 70.0,
                ..Needs::default()
            },
            personality: Personality::default(),
            window,
            work: Rect::new(0, 0, 1920, 1040),
            scale: 1.0,
            peers: &[],
            terrain: &TEST_TERRAIN,
            support: None,
            window_terrain: true,
            do_not_disturb: false,
            dnd_span: None,
            jump_envelope: JumpEnvelope::DEV_FIXED,
            max_jump_hops: crate::terrain::MAX_JUMP_HOPS,
            action_weights: ActionWeights::DEV_FIXED,
            use_fixed_action_weights: USE_FIXED_DEV_WEIGHTS,
            window_pass_mode: WindowPassMode::Block,
            allow_pass_without_exit: false,
        }
    }

    fn window() -> Rect {
        Rect::new(1700, 1040 - 288, 192, 288)
    }

    /// 跳过睡前/醒后可能插入的 1.4s 打哈欠，返回结束后的单调时刻。
    fn skip_yawn(b: &mut BehaviorState, c: &Context, mut t: u64) -> u64 {
        for _ in 0..20 {
            if b.current != Behavior::Yawn {
                break;
            }
            t += 100;
            b.tick(MonoMs(t), 100, c);
        }
        t
    }

    #[test]
    fn tired_cat_walks_to_nest_and_sleeps() {
        let mut perception = Perception::new();
        perception.presence = Presence::Active;
        let nest = Point::new(1700, 752);
        let mut b = BehaviorState::new(nest, 3);
        let mut c = ctx(&perception, window());
        c.needs.fatigue = 85.0;
        // 极困时先打哈欠再回窝。
        b.tick(MonoMs(0), 83, &c);
        assert_eq!(b.current, Behavior::Yawn);
        let t = skip_yawn(&mut b, &c, 0);
        assert_eq!(b.current, Behavior::Walk);
        assert!(b.is_walking_to_nest());
        // 走到窝里就睡。
        c.window = Rect::new(nest.x, nest.y, 192, 288);
        b.tick(MonoMs(t + 1000), 83, &c);
        assert_eq!(b.current, Behavior::Sleep);
        let pose = b.pose(MonoMs(t + 1000), &Pose::default());
        assert_eq!(pose.mode, BodyMode::Lie);
        assert_eq!(pose.prop, Prop::Nest);
        assert_eq!(pose.eye_open, 0.0);
        // 解乏之后才醒，醒了先可选打哈欠再伸懒腰。
        c.needs.fatigue = 5.0;
        b.tick(MonoMs(t + 30_000), 83, &c);
        assert!(matches!(b.current, Behavior::Yawn | Behavior::Stretch));
        skip_yawn(&mut b, &c, t + 30_000);
        assert_eq!(b.current, Behavior::Stretch);
    }

    #[test]
    fn awake_budget_sends_cat_home_even_when_rested() {
        let perception = Perception::new();
        let mut b = BehaviorState::new(Point::new(0, 0), 5);
        let c = ctx(&perception, window());
        // 预算最多 8 分钟，一拍一秒地走十分钟。
        for s in 1..=600u64 {
            b.tick(MonoMs(s * 1000), 1000, &c);
        }
        assert!(
            matches!(b.current, Behavior::Walk | Behavior::Sleep),
            "{:?}",
            b.current
        );
    }

    #[test]
    fn exciting_cursor_leads_to_watch_then_chase() {
        let mut perception = Perception::new();
        perception.input_available = true;
        perception.cursor = Some(Point::new(window().x + 129 + 120, window().y + 96 + 69));
        perception.cursor_speed = 900.0;
        let mut b = BehaviorState::new(Point::new(0, 0), 9);
        let c = ctx(&perception, window());
        let mut saw_watch = false;
        let mut saw_chase = false;
        for i in 1..=40u64 {
            b.tick(MonoMs(i * 100), 100, &c);
            saw_watch |= b.current == Behavior::Watch;
            saw_chase |= b.current == Behavior::ChaseCursor;
        }
        assert!(saw_watch, "兴趣涨起来之前该先盯着看");
        assert!(saw_chase, "兴趣满了该去追");
    }

    #[test]
    fn typing_owner_gets_a_typing_cat_then_a_cooldown() {
        let mut perception = Perception::new();
        perception.activity = 0.6;
        let mut b = BehaviorState::new(Point::new(0, 0), 11);
        let c = ctx(&perception, window());
        let mut typed = false;
        for i in 1..=300u64 {
            b.tick(MonoMs(i * 100), 100, &c);
            if b.current == Behavior::Type {
                typed = true;
                let pose = b.pose(MonoMs(i * 100), &Pose::default());
                assert_eq!(pose.prop, Prop::Keyboard);
                assert_eq!(pose.mode, BodyMode::Sit);
            }
        }
        assert!(typed, "主人一直敲键盘，猫该掏键盘");
    }

    #[test]
    fn walking_moves_the_window_toward_the_target() {
        let perception = Perception::new();
        let mut b = BehaviorState::new(Point::new(0, 0), 13);
        b.set_wander(WanderFrequency::Normal);
        let c = ctx(&perception, window());
        // 反复将散步计时拨到目标值，直到加权池抽中走动，验证会挪动窗口并贴着地面线。
        let mut moved = None;
        for i in 1..=200u64 {
            if b.current == Behavior::Idle {
                b.wander_idle_ms = b.wander_target_ms;
            }
            moved = b.tick(MonoMs(i * 100), 100, &c).move_to;
            if b.current == Behavior::Walk {
                break;
            }
        }
        assert_eq!(b.current, Behavior::Walk);
        let to = moved.expect("走动就该挪窗口");
        assert!(to.y == floor_y(&c.work, &c.window));
    }

    #[test]
    fn wander_off_never_wanders_but_still_types_and_sleeps() {
        let perception = Perception::new();
        let mut b = BehaviorState::new(Point::new(1700, 752), 31);
        b.set_wander(WanderFrequency::Off);
        b.awake_budget_ms = 10 * 60_000;
        let c = ctx(&perception, window());
        for s in 1..=300u64 {
            b.tick(MonoMs(s * 1000), 1000, &c);
            assert!(
                matches!(b.current, Behavior::Idle | Behavior::Groom | Behavior::Yawn),
                "关闭自主散步后不应随机走动，现在 {:?}",
                b.current
            );
        }
        // 主人敲键盘仍能触发敲键盘。
        let mut active = Perception::new();
        active.activity = 0.7;
        let c_active = ctx(&active, window());
        let mut typed = false;
        for s in 301..=340u64 {
            b.tick(MonoMs(s * 1000), 1000, &c_active);
            typed |= b.current == Behavior::Type;
        }
        assert!(typed, "关闭散步不影响敲键盘陪伴");
        // 累了仍会回窝睡觉。
        let mut c_tired = ctx(&perception, window());
        c_tired.needs.fatigue = 85.0;
        let mut walked_home = false;
        for s in 341..=370u64 {
            b.tick(MonoMs(s * 1000), 1000, &c_tired);
            walked_home |= b.current == Behavior::Walk && b.is_walking_to_nest()
                || b.current == Behavior::Sleep;
        }
        assert!(walked_home, "关闭散步不影响回窝睡觉");
    }

    #[test]
    fn wander_rare_waits_longer_than_normal() {
        let perception = Perception::new();
        let c = ctx(&perception, window());
        let first_walk_sec = |mode: WanderFrequency| -> Option<u64> {
            let mut b = BehaviorState::new(Point::new(1700, 752), 41);
            b.set_wander(mode);
            b.awake_budget_ms = 10 * 60_000;
            for s in 1..=240u64 {
                b.tick(MonoMs(s * 1000), 1000, &c);
                if b.current == Behavior::Walk {
                    return Some(s);
                }
            }
            None
        };
        let normal = first_walk_sec(WanderFrequency::Normal).expect("Normal 应很快散步");
        let rare = first_walk_sec(WanderFrequency::Rare).expect("Rare 应在 240s 内散步");
        assert!((9..=60).contains(&normal), "normal={normal}");
        assert!(rare >= 45, "rare={rare}");
        assert!(rare > normal, "rare={rare} normal={normal}");
    }

    /// 像 World 那样跑一遍：行为层给的位置先夹进工作区，再写回窗口。
    fn run(b: &mut BehaviorState, c: &mut Context, now: MonoMs, dt_ms: u64) {
        if let Some(p) = b.tick(now, dt_ms, c).move_to {
            let p = clamp_point(p, &c.work, &c.window);
            c.window = Rect::new(p.x, p.y, c.window.w, c.window.h);
        }
    }

    #[test]
    fn chase_gives_up_when_patience_runs_out() {
        // 光标贴着屏幕左缘：头的偏移把目标顶出工作区，窗口夹在边上永远差一点，扑不到。
        let mut perception = Perception::new();
        perception.input_available = true;
        perception.cursor = Some(Point::new(60, 752 + 96 + 69));
        perception.cursor_speed = 141.0;
        let mut b = BehaviorState::new(Point::new(0, 0), 17);
        let mut c = ctx(&perception, Rect::new(0, 752, 192, 288));
        let mut states = Vec::new();
        for i in 1..=200u64 {
            run(&mut b, &mut c, MonoMs(i * 83), 83);
            states.push(b.current);
        }
        let start = states
            .iter()
            .position(|s| *s == Behavior::ChaseCursor)
            .expect("兴趣涨满该去追");
        let len = states[start..]
            .iter()
            .position(|s| *s != Behavior::ChaseCursor)
            .unwrap();
        // 耐心 7 秒，一拍 83 毫秒。
        assert!((80..=90).contains(&len), "追了 {len} 拍");
        // 放弃之后清零兴趣与停留计时：需重新停满 1.2s 才会再次盯着看，不会立刻又追。
        let after = &states[start + len..(start + len + 35).min(states.len())];
        assert!(
            !after.contains(&Behavior::ChaseCursor),
            "放弃后马上又追：{:?}",
            &states[start + len..]
        );
        assert!(after.contains(&Behavior::Watch), "{after:?}");
    }

    #[test]
    fn pounce_ends_the_hunt() {
        let mut perception = Perception::new();
        perception.input_available = true;
        perception.cursor = Some(Point::new(1000 + 129 + 30, 752 + 96 + 69));
        perception.cursor_speed = 141.0;
        let mut b = BehaviorState::new(Point::new(0, 0), 19);
        let mut c = ctx(&perception, Rect::new(1000, 752, 192, 288));
        b.interest = 1.0;
        b.near_cursor_ms = INTERACT_DWELL_MS;
        // 光标就在扑的范围内，一追上就扑。
        b.tick(MonoMs(100), 83, &c);
        assert_eq!(b.current, Behavior::Pounce);
        // 扑过了这一轮就结束，想再追得重新停留并看上它。
        assert_eq!(b.interest, 0.0);
        let mut states = Vec::new();
        for i in 2..=32u64 {
            run(&mut b, &mut c, MonoMs(i * 100), 100);
            states.push(b.current);
        }
        assert!(states.contains(&Behavior::Watch), "{states:?}");
        assert!(
            !states.contains(&Behavior::ChaseCursor),
            "扑完立刻又追：{states:?}"
        );
    }

    #[test]
    fn brief_pass_through_does_not_trigger_watch_or_chase() {
        let mut perception = Perception::new();
        perception.input_available = true;
        perception.cursor = Some(Point::new(window().x + 96 + 100, window().y + 96 + 69));
        perception.cursor_speed = 1200.0;
        let mut b = BehaviorState::new(Point::new(0, 0), 29);
        let c = ctx(&perception, window());
        // 快速划过 700ms（未满 1200ms），不该进入盯着看或追逐。
        for i in 1..=7u64 {
            b.tick(MonoMs(i * 100), 100, &c);
            assert_eq!(b.current, Behavior::Idle, "短暂路过不应触发互动");
        }
    }

    #[test]
    fn nest_walk_survives_a_smaller_work_area() {
        let mut perception = Perception::new();
        perception.presence = Presence::Active;
        let mut b = BehaviorState::new(Point::new(1700, 752), 23);
        let mut c = ctx(&perception, Rect::new(1000, 752, 192, 288));
        c.needs.fatigue = 85.0;
        b.tick(MonoMs(0), 0, &c);
        let t = skip_yawn(&mut b, &c, 0);
        assert!(b.is_walking_to_nest());
        // 走到一半右边的显示器被拔了，窝落在活动范围外。回窝没有超时，目标不重新夹就永远走着。
        c.work = Rect::new(0, 0, 1200, 1040);
        let mut slept = false;
        for i in 1..=100u64 {
            run(&mut b, &mut c, MonoMs(t + i * 83), 83);
            slept |= b.current == Behavior::Sleep;
        }
        assert!(
            slept,
            "目标被夹到够得着的地方，走到了就该睡，现在 {:?}",
            b.current
        );
    }

    #[test]
    fn only_idle_and_watch_follow_the_cursor() {
        let mut perception = Perception::new();
        perception.presence = Presence::Active;
        let mut b = BehaviorState::new(Point::new(0, 752), 1);
        let mut c = ctx(&perception, window());
        // 发呆时朝向来自动画层，行为层不碰。
        assert!(
            b.pose(
                MonoMs(0),
                &Pose {
                    flip: true,
                    ..Pose::default()
                }
            )
            .flip
        );
        // 朝左走回窝，朝向归行为层。
        c.needs.fatigue = 85.0;
        b.tick(MonoMs(0), 0, &c);
        let t = skip_yawn(&mut b, &c, 0);
        assert_eq!(b.current, Behavior::Walk);
        assert!(b.pose(MonoMs(t), &Pose::default()).flip);
        // 到窝里睡下，保持着走进来的方向，不跟动画层翻身。
        c.window = Rect::new(0, 752, 192, 288);
        b.tick(MonoMs(t + 83), 83, &c);
        assert_eq!(b.current, Behavior::Sleep);
        assert!(
            b.pose(
                MonoMs(t + 83),
                &Pose {
                    flip: false,
                    ..Pose::default()
                }
            )
            .flip
        );
    }

    #[test]
    fn a_vertical_step_keeps_the_heading() {
        let mut perception = Perception::new();
        perception.presence = Presence::Active;
        // 窝在正下方，累坏的猫直直往下走。
        let mut b = BehaviorState::new(Point::new(500, 752), 3);
        b.facing_left = true;
        let mut c = ctx(&perception, Rect::new(500, 200, 192, 288));
        c.needs.fatigue = 90.0;
        b.tick(MonoMs(0), 0, &c);
        let t = skip_yawn(&mut b, &c, 0);
        assert_eq!(b.current, Behavior::Walk);
        b.tick(MonoMs(t + 83), 83, &c);
        assert!(b.facing_left, "竖直走不该把朝左的猫翻成朝右");
        // 横向的一步照旧按前进方向定朝向：窝在右边，朝左的猫转身朝右。
        let mut b = BehaviorState::new(Point::new(900, 752), 3);
        b.facing_left = true;
        let mut c = ctx(&perception, Rect::new(500, 752, 192, 288));
        c.needs.fatigue = 90.0;
        b.tick(MonoMs(0), 0, &c);
        let t = skip_yawn(&mut b, &c, 0);
        b.tick(MonoMs(t + 83), 83, &c);
        assert!(!b.facing_left, "往右走该朝右");
    }

    #[test]
    fn bubble_expires() {
        let mut b = BehaviorState::new(Point::new(0, 0), 1);
        b.say("喵", MonoMs(10), 1000);
        assert_eq!(b.bubble(MonoMs(500)), Some("喵"));
        assert_eq!(b.bubble(MonoMs(2000)), None);
    }

    #[test]
    fn step_toward_stops_exactly_at_target() {
        let (p, done) = step_toward(Point::new(0, 0), Point::new(10, 0), 4.0);
        assert_eq!((p, done), (Point::new(4, 0), false));
        let (p, done) = step_toward(Point::new(8, 0), Point::new(10, 0), 4.0);
        assert_eq!((p, done), (Point::new(10, 0), true));
    }

    #[test]
    fn peer_cat_triggers_greet_chase_nuzzle_and_cooldown() {
        use crate::event::PeerCat;
        use crate::gaze::GazeTarget;
        use crate::time::UnixMs;
        use crate::world::World;

        let work = Rect::new(0, 0, 1920, 1040);
        let mut world = World::new(Point::new(200, 752), Point::new(192, 288), work, 42);
        let before_happy = world.needs().happiness;
        let peer = PeerCat {
            id: "peer-b".into(),
            pos: Point::new(720, 752),
            head: Point::new(785, 917),
            facing_left: true,
        };
        world.handle(crate::event::Event::Peers(vec![peer.clone()]));

        let mut saw_greet = false;
        let mut saw_external_gaze = false;
        let mut saw_chase = false;
        let mut saw_nuzzle = false;
        let mut saw_idle_after_nuzzle = false;

        // 模拟 12 秒，每拍 100ms：先对看 1.6s -> 追过去 -> 蹭蹭 2.2s -> 冷却回发呆。
        for i in 1..=120u64 {
            let now = MonoMs(i * 100);
            world.handle(crate::event::Event::Observe {
                now: UnixMs(1_700_000_000_000 + i * 100),
                mono: now,
                idle_ms: 0,
                offset_secs: 0,
            });
            world.handle(crate::event::Event::Tick { now });
            match world.behavior() {
                Behavior::Greet => {
                    saw_greet = true;
                    if world.gaze_target() == GazeTarget::External(peer.head) {
                        saw_external_gaze = true;
                    }
                }
                Behavior::ChasePeer => saw_chase = true,
                Behavior::Nuzzle => {
                    saw_nuzzle = true;
                    let pose = world.pose(now);
                    assert_eq!(pose.blush, 1.0, "蹭蹭时应该脸红");
                }
                Behavior::Idle if saw_nuzzle => {
                    saw_idle_after_nuzzle = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_greet, "看到同伴后应先停下来对看");
        assert!(saw_external_gaze, "对看时视线应盯向同伴头部");
        assert!(saw_chase, "对看结束后应追向同伴");
        assert!(saw_nuzzle, "追到同伴身边后应进入蹭蹭");
        assert!(saw_idle_after_nuzzle, "蹭蹭结束后应进入冷却回到发呆");
        assert!(
            world.needs().happiness > before_happy,
            "蹭蹭应提升开心值：{before_happy} -> {}",
            world.needs().happiness
        );
        assert!(
            (world.pos.x - peer.pos.x).abs() <= 200,
            "猫应已跑到同伴附近：pos={} peer={}",
            world.pos.x,
            peer.pos.x
        );
    }
}

#[cfg(test)]
mod r9b_spec_tests {
    use super::*;
    use crate::{
        apps::Category,
        behavior::state::{
            ActionPayload, ActionPlan, MAX_PLAN_STEPS, PENDING_REQUEST_TTL_MS, PlanStep, StepFail,
        },
        perceive::{Presence, WindowInfo},
    };

    static PLAN_TERRAIN: std::sync::LazyLock<crate::terrain::TerrainMap> =
        std::sync::LazyLock::new(|| {
            crate::terrain::TerrainMap::new(
                0,
                Rect::new(0, 0, 1920, 1040),
                Rect::new(0, 0, 192, 288),
                1.0,
            )
        });

    fn ctx<'a>(perception: &'a Perception, window: Rect) -> Context<'a> {
        Context {
            perception,
            needs: Needs {
                hunger: 30.0,
                thirst: 25.0,
                fatigue: 20.0,
                weight: 30.0,
                happiness: 70.0,
                ..Needs::default()
            },
            personality: Personality::default(),
            window,
            work: Rect::new(0, 0, 1920, 1040),
            scale: 1.0,
            peers: &[],
            terrain: &PLAN_TERRAIN,
            support: None,
            window_terrain: true,
            do_not_disturb: false,
            dnd_span: None,
            jump_envelope: JumpEnvelope::DEV_FIXED,
            max_jump_hops: crate::terrain::MAX_JUMP_HOPS,
            action_weights: ActionWeights::DEV_FIXED,
            use_fixed_action_weights: USE_FIXED_DEV_WEIGHTS,
            window_pass_mode: WindowPassMode::Block,
            allow_pass_without_exit: false,
        }
    }

    #[test]
    fn action_plan_enforces_four_step_cap_without_overwriting() {
        let mut plan = ActionPlan::new();
        for _ in 0..MAX_PLAN_STEPS {
            assert!(plan.push(PlanStep::new(
                Behavior::Idle,
                ActionPayload::None,
                StepFail::Abort
            )));
        }
        assert_eq!(plan.len(), MAX_PLAN_STEPS);
        assert!(!plan.push(PlanStep::new(
            Behavior::Sleep,
            ActionPayload::None,
            StepFail::Abort
        )));
        assert_eq!(plan.last_behavior(), Some(Behavior::Idle));
        assert!(plan.pop().is_some());
        assert!(plan.push(PlanStep::new(
            Behavior::Stretch,
            ActionPayload::None,
            StepFail::Abort
        )));
        assert_eq!(plan.last_behavior(), Some(Behavior::Stretch));
    }

    #[test]
    fn pending_request_waits_for_pounce_and_respects_ttl() {
        let perception = Perception::new();
        let c = ctx(&perception, Rect::new(500, 752, 192, 288));
        let mut b = BehaviorState::new(Point::new(500, 752), 5);
        // Pounce 为 PhysicalOnly，期间外部 Stretch 进入单槽待办。
        b.perform(Behavior::Pounce, MonoMs(100), &c);
        assert_eq!(b.current, Behavior::Pounce);
        b.perform(Behavior::Stretch, MonoMs(200), &c);
        assert_eq!(b.current, Behavior::Pounce);
        // 800ms 后 Pounce 结束（1000ms），待办在 2000ms TTL 内应被消费。
        b.tick(MonoMs(1000), 100, &c);
        b.tick(MonoMs(1100), 100, &c);
        assert_eq!(b.current, Behavior::Stretch);

        // 超过 TTL 的待办应被自动丢弃。
        let mut b2 = BehaviorState::new(Point::new(500, 752), 5);
        b2.perform(Behavior::Pounce, MonoMs(0), &c);
        b2.perform(Behavior::Stretch, MonoMs(10), &c);
        b2.tick(MonoMs(10 + PENDING_REQUEST_TTL_MS + 1), 100, &c);
        assert_ne!(b2.current, Behavior::Stretch);
    }

    #[test]
    fn inv_a9_fullscreen_quiet_suppresses_disruptive_actions() {
        let mut perception = Perception::new();
        perception.presence = Presence::Active;
        perception.input_available = true;
        perception.activity = 0.9;
        perception.cursor = Some(Point::new(620, 820));
        perception.cursor_speed = 900.0;
        perception.snapshot_windows(vec![WindowInfo {
            id: 1,
            pid: 1,
            rect: Rect::new(0, 0, 1920, 1080),
            title: "Game".into(),
            app: "game.exe".into(),
            category: Category::Other,
            minimized: false,
            fullscreen: true,
        }]);
        let mut b = BehaviorState::new(Point::new(500, 752), 9);
        b.set_wander(WanderFrequency::Normal);
        b.awake_budget_ms = 60 * 60_000;
        b.interest = 1.0;
        b.near_cursor_ms = INTERACT_DWELL_MS;
        let c = ctx(&perception, Rect::new(500, 752, 192, 288));
        for i in 1..=300u64 {
            b.tick(MonoMs(i * 100), 100, &c);
            assert!(
                !matches!(
                    b.current,
                    Behavior::Walk
                        | Behavior::Watch
                        | Behavior::ChaseCursor
                        | Behavior::Type
                        | Behavior::Greet
                ),
                "全屏安静模式不应触发 {:?}",
                b.current
            );
        }
    }
}
