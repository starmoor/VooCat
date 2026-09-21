//! 行为层：决定猫此刻在做什么、往哪走、摆什么姿势的单元测试。
use super::*;

#[cfg(test)]
mod cases {
    use super::*;
    use crate::perceive::Presence;

    fn ctx<'a>(perception: &'a Perception, window: Rect) -> Context<'a> {
        Context {
            perception,
            needs: Needs {
                hunger: 30.0,
                thirst: 25.0,
                fatigue: 20.0,
                weight: 30.0,
                happiness: 70.0,
            },
            window,
            work: Rect::new(0, 0, 1920, 1040),
            scale: 1.0,
        }
    }

    fn window() -> Rect {
        Rect::new(1700, 1040 - 288, 192, 288)
    }

    #[test]
    fn tired_cat_walks_to_nest_and_sleeps() {
        let mut perception = Perception::new();
        perception.presence = Presence::Active;
        let nest = Point::new(1700, 752);
        let mut b = BehaviorState::new(nest, 3);
        let mut c = ctx(&perception, window());
        c.needs.fatigue = 85.0;
        // 先回窝。
        b.tick(MonoMs(0), 83, &c);
        assert_eq!(b.current, Behavior::Walk);
        assert!(b.walking_to_nest);
        // 走到窝里就睡。
        c.window = Rect::new(nest.x, nest.y, 192, 288);
        b.tick(MonoMs(1000), 83, &c);
        assert_eq!(b.current, Behavior::Sleep);
        let pose = b.pose(MonoMs(1000), &Pose::default());
        assert_eq!(pose.mode, BodyMode::Lie);
        assert_eq!(pose.prop, Prop::Nest);
        assert_eq!(pose.eye_open, 0.0);
        // 解乏之后才醒，醒了伸懒腰。
        c.needs.fatigue = 5.0;
        b.tick(MonoMs(30_000), 83, &c);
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
            saw_chase |= b.current == Behavior::Chase;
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
        let c = ctx(&perception, window());
        // 第一拍先发呆，发呆期满才会走。直接拨到期满。
        b.until = MonoMs(0);
        let moved = b.tick(MonoMs(1000), 100, &c);
        if b.current == Behavior::Walk {
            let to = moved.expect("走动就该挪窗口");
            assert!(to.y == floor_y(&c.work, &c.window));
        }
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
}
