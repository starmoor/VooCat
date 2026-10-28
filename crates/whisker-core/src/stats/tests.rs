//! 数值模型：七个变量按小时速率积分及互相牵制的单元测试。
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
    fn personality_is_deterministic_and_effective_lively_responds_to_age_and_weight() {
        let a = Personality::from_seed(12345);
        let b = Personality::from_seed(12345);
        let c = Personality::from_seed(54321);
        assert_eq!(a, b);
        assert_ne!(a, c);
        for v in [a.temperament, a.affectionate, a.curious] {
            assert!((0.0..=100.0).contains(&v));
        }
        let fit = Needs::default();
        assert!(!a.label(&fit, DEFAULT_AGE_MONTHS).is_empty());

        // 幼猫比老年猫更活泼，肥胖让猫更难活泼但绝不锁死为 0。
        let p = Personality::default();
        let kitten = p.effective_lively(&fit, 4.0);
        let adult = p.effective_lively(&fit, 48.0);
        let senior = p.effective_lively(&fit, 180.0);
        assert!(
            kitten > adult && adult > senior,
            "{kitten} > {adult} > {senior}"
        );

        let chonky = Needs {
            weight: 100.0,
            ..fit
        };
        let chonky_lively = p.effective_lively(&chonky, 180.0);
        assert!(
            chonky_lively < senior && chonky_lively > 0.0,
            "{chonky_lively}"
        );
        assert!((p.effective_lazy(&chonky, 180.0) + chonky_lively - 100.0).abs() < 1e-4);

        // 品种解析与年龄老化（无寿命死亡）。
        let breed = Breed::from_seed(12345);
        assert_eq!(Breed::parse(breed.as_str()), Some(breed));
        assert_eq!(Breed::parse(breed.label()), Some(breed));
        assert_eq!(format_age(6.0), "6个月");
        assert_eq!(format_age(18.0), "1岁半");
        assert_eq!(format_age(24.0), "2岁");
        assert!(advance_age(12.0, 60 * 86_400_000) > 13.5);
        assert_eq!(
            advance_age(MAX_AGE_MONTHS, 365 * 86_400_000),
            MAX_AGE_MONTHS
        );
    }

    #[test]
    fn adenosine_awake_saturates_and_respects_weight_energy_and_step_size() {
        let mut s = Stats::default();
        let f0 = s.get(Stat::Fatigue);
        s.advance_adenosine(BodyState::Awake, HOUR, AdenosineRates::NEUTRAL);
        let f1 = s.get(Stat::Fatigue);
        s.advance_adenosine(BodyState::Awake, 14 * HOUR, AdenosineRates::NEUTRAL);
        let f15 = s.get(Stat::Fatigue);
        s.advance_adenosine(BodyState::Awake, HOUR, AdenosineRates::NEUTRAL);
        let f16 = s.get(Stat::Fatigue);
        assert!(f0 < f1 && f1 < f15 && f15 < f16 && f16 < 100.0);
        assert!(
            (f1 - f0) > (f16 - f15),
            "腺苷积累应随逼近上限 100 递减: first={}, late={}",
            f1 - f0,
            f16 - f15
        );

        // 其余六项沿用既定速率。
        let mut lin = Stats::default();
        let mut ad = Stats::default();
        lin.advance(BodyState::Awake, HOUR);
        ad.advance_adenosine(BodyState::Awake, HOUR, AdenosineRates::NEUTRAL);
        assert!((lin.get(Stat::Hunger) - ad.get(Stat::Hunger)).abs() < 1e-5);
        assert!((lin.get(Stat::Thirst) - ad.get(Stat::Thirst)).abs() < 1e-5);
        assert!((lin.get(Stat::Weight) - ad.get(Stat::Weight)).abs() < 1e-5);

        // 步长一致性：单次 2 小时与 120 × 1 分钟基本一致。
        let mut coarse = Stats::default();
        let mut fine = Stats::default();
        coarse.advance_adenosine(BodyState::Awake, 2 * HOUR, AdenosineRates::NEUTRAL);
        for _ in 0..120 {
            fine.advance_adenosine(BodyState::Awake, 60_000, AdenosineRates::NEUTRAL);
        }
        assert!(
            (coarse.get(Stat::Fatigue) - fine.get(Stat::Fatigue)).abs() < 0.05,
            "coarse={}, fine={}",
            coarse.get(Stat::Fatigue),
            fine.get(Stat::Fatigue)
        );

        // 体重与精力基因调制。
        let mut heavy = Stats::default();
        heavy.apply_deltas(&[Delta {
            stat: Stat::Weight,
            amount: 60.0,
        }]);
        let mut light = Stats::default();
        heavy.advance_adenosine(BodyState::Awake, 2 * HOUR, AdenosineRates::NEUTRAL);
        light.advance_adenosine(BodyState::Awake, 2 * HOUR, AdenosineRates::NEUTRAL);
        assert!(heavy.get(Stat::Fatigue) > light.get(Stat::Fatigue));

        let mut fast = Stats::new(Genes {
            energy: 1.5,
            ..Genes::default()
        });
        let mut zero = Stats::new(Genes {
            energy: 0.0,
            ..Genes::default()
        });
        fast.advance_adenosine(BodyState::Awake, 2 * HOUR, AdenosineRates::NEUTRAL);
        zero.advance_adenosine(BodyState::Awake, 2 * HOUR, AdenosineRates::NEUTRAL);
        assert!(fast.get(Stat::Fatigue) > light.get(Stat::Fatigue));
        assert!((zero.get(Stat::Fatigue) - f0).abs() < 1e-6);
    }

    #[test]
    fn adenosine_sleep_clears_exponentially_with_residual_and_sanitizes_rates() {
        let with_sleep = |ms: u64, rates: AdenosineRates| {
            let mut s = Stats::default();
            s.restore_needs(Needs {
                fatigue: 80.0,
                ..Needs::default()
            });
            s.advance_adenosine(BodyState::Sleeping, ms, rates);
            s.get(Stat::Fatigue)
        };
        let nap_30m = with_sleep(30 * 60_000, AdenosineRates::NEUTRAL);
        let nap_1h = with_sleep(HOUR, AdenosineRates::NEUTRAL);
        let sleep_4h = with_sleep(4 * HOUR, AdenosineRates::NEUTRAL);
        let sleep_8h = with_sleep(8 * HOUR, AdenosineRates::NEUTRAL);
        assert!(80.0 > nap_30m && nap_30m > nap_1h && nap_1h > sleep_4h);
        assert!(
            sleep_4h > sleep_8h && sleep_8h > 0.0,
            "深睡 8 小时应保留合理余量而非突降归零: {sleep_8h}"
        );
        assert!(
            (sleep_4h - 80.0 * (-4.0f32 / 3.2).exp()).abs() < 0.05,
            "sleep_4h={sleep_4h}"
        );

        let deep_rate = with_sleep(
            4 * HOUR,
            AdenosineRates {
                awake_mult: 1.0,
                sleep_mult: 1.25,
            },
        );
        let light_rate = with_sleep(
            4 * HOUR,
            AdenosineRates {
                awake_mult: 1.0,
                sleep_mult: 0.85,
            },
        );
        assert!(deep_rate < sleep_4h && sleep_4h < light_rate);

        // 非有限与越界倍率安全回退/钳制。
        let nan_f = with_sleep(
            2 * HOUR,
            AdenosineRates {
                awake_mult: f32::NAN,
                sleep_mult: f32::INFINITY,
            },
        );
        assert!((nan_f - with_sleep(2 * HOUR, AdenosineRates::NEUTRAL)).abs() < 1e-5);
        let lo_f = with_sleep(
            2 * HOUR,
            AdenosineRates {
                awake_mult: -5.0,
                sleep_mult: -5.0,
            },
        );
        let clamped_lo = with_sleep(
            2 * HOUR,
            AdenosineRates {
                awake_mult: 0.2,
                sleep_mult: 0.2,
            },
        );
        assert!((lo_f - clamped_lo).abs() < 1e-5);
    }
}
