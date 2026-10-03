//! 数值模型：饥饿、口渴、疲劳、肥胖、开心五个变量，按小时速率积分，变量之间互相牵制的单元测试。
use super::*;

#[cfg(test)]
mod cases {
    use super::*;

    const HOUR: u64 = 3_600_000;

    #[test]
    fn waking_hours_make_hungry_thirsty_tired() {
        let mut s = Stats::default();
        let before = s.needs();
        s.advance(BodyState::Awake, HOUR);
        let after = s.needs();
        assert!(after.hunger > before.hunger);
        assert!(after.thirst > before.thirst);
        assert!(after.fatigue > before.fatigue);
        assert!(after.weight < before.weight);
    }

    #[test]
    fn sleeping_restores_and_burns_less() {
        let mut s = Stats::default();
        s.apply(Action::Play);
        s.apply(Action::Play);
        let tired = s.get(Stat::Fatigue);
        let hungry_before = s.get(Stat::Hunger);
        s.advance(BodyState::Sleeping, 4 * HOUR);
        assert_eq!(s.get(Stat::Fatigue), 0.0, "睡四小时应当解完乏");
        assert!(tired > 30.0);
        // 睡觉时每小时只饿 2.5，醒着是 5。
        assert!((s.get(Stat::Hunger) - hungry_before - 10.0).abs() < 0.5);
    }

    #[test]
    fn overfeeding_makes_fat() {
        let mut s = Stats::default();
        let w0 = s.get(Stat::Weight);
        // 不饿还连喂三次。
        s.apply(Action::Eat);
        s.apply(Action::Eat);
        s.apply(Action::Eat);
        let w1 = s.get(Stat::Weight);
        assert!(w1 - w0 > 4.0, "不饿时喂食应当明显增重 {w0} -> {w1}");
        // 饿的时候喂，增重少。
        let mut t = Stats::default();
        t.advance(BodyState::Awake, 12 * HOUR);
        assert!(t.get(Stat::Hunger) > 70.0);
        let tw0 = t.get(Stat::Weight);
        t.apply(Action::Eat);
        assert!(t.get(Stat::Weight) - tw0 < 6.0);
    }

    #[test]
    fn happiness_suffers_when_needs_are_high() {
        let mut s = Stats::default();
        s.advance(BodyState::Awake, 12 * HOUR);
        assert!(s.needs().happiness < 60.0, "{:?}", s.needs());
        assert!(s.mood() < 0.2);
    }

    #[test]
    fn values_stay_in_range() {
        let mut s = Stats::default();
        s.advance(BodyState::Awake, 100 * HOUR);
        for stat in STATS {
            let v = s.get(stat);
            assert!((0.0..=100.0).contains(&v), "{stat:?} = {v}");
        }
        assert!(s.urge().is_some(), "三样都满时应当给出最迫切的一件");
    }

    #[test]
    fn urge_picks_the_worst() {
        let mut s = Stats::default();
        s.apply_deltas(&[
            Delta {
                stat: Stat::Thirst,
                amount: 80.0,
            },
            Delta {
                stat: Stat::Hunger,
                amount: 50.0,
            },
        ]);
        assert_eq!(s.urge(), Some(Stat::Thirst));
    }

    #[test]
    fn genes_change_pace() {
        let mut plain = Stats::default();
        let mut glutton = Stats::new(Genes {
            appetite: 2.0,
            ..Genes::default()
        });
        plain.advance(BodyState::Awake, HOUR);
        glutton.advance(BodyState::Awake, HOUR);
        assert!(glutton.get(Stat::Hunger) > plain.get(Stat::Hunger) + 3.0);
    }

    #[test]
    fn play_builds_muscle_and_body_weight_tracks_fat_and_muscle() {
        let mut s = Stats::default();
        let m0 = s.get(Stat::Muscle);
        let bw0 = s.needs().body_weight_kg();
        assert!((4.0..=5.0).contains(&bw0), "默认体重约 4.5kg: {bw0}");
        s.apply(Action::Play);
        assert!(s.get(Stat::Muscle) > m0, "玩耍应提升肌肉量");
        // 增肥后体重明显上升。
        s.apply_deltas(&[Delta {
            stat: Stat::Weight,
            amount: 50.0,
        }]);
        assert!(s.needs().body_weight_kg() > bw0 + 1.5);
    }

    #[test]
    fn personality_is_deterministic_and_labeled() {
        let a = Personality::from_seed(12345);
        let b = Personality::from_seed(12345);
        let c = Personality::from_seed(54321);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(!a.label().is_empty());
        for v in [a.lively, a.affectionate, a.curious, a.chill] {
            assert!((0.0..=100.0).contains(&v));
        }
    }
}
