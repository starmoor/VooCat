//! 行为层：决定猫此刻在做什么、往哪走、摆什么姿势的单元测试。
//! 子模块导航：追逐与同伴互动单测 `chase_and_peer`、伴睡不打扰单测 `peer_sleep`、待机姿演变单测 `idle_lie`。

#[cfg(test)]
mod chase_and_peer;
#[cfg(test)]
mod idle_lie;
#[cfg(test)]
mod peer_sleep;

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

    pub(super) fn ctx<'a>(perception: &'a Perception, window: Rect) -> Context<'a> {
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
            age_months: 12.0,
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
            affect: crate::affect::Affect::default(),
        }
    }

    pub(super) fn window() -> Rect {
        Rect::new(1700, 1040 - 288, 192, 288)
    }

    /// 跳过睡前/醒后可能插入的 1.4s 打哈欠，返回结束后的单调时刻。
    pub(super) fn skip_yawn(b: &mut BehaviorState, c: &Context, mut t: u64) -> u64 {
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
    pub(super) fn run(b: &mut BehaviorState, c: &mut Context, now: MonoMs, dt_ms: u64) {
        if let Some(p) = b.tick(now, dt_ms, c).move_to {
            let p = clamp_point(p, &c.work, &c.window);
            c.window = Rect::new(p.x, p.y, c.window.w, c.window.h);
        }
    }
}
