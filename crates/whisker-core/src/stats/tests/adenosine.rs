//! 腺苷疲劳积累饱和、体重/精力调制、指数睡眠清除与异常倍率钳制单元测试。

use super::*;

const HOUR: u64 = 3_600_000;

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
