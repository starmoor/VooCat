//! 行为与微动作统计钩子的基础计数与长时确定性泊松分布回归测试。
//! 子模块导航：防抖与安静聚焦回归测试 `focus_and_stability`。

mod focus_and_stability;

use crate::{
    affect::Affect,
    geom::{Point, Rect},
    mind::FlavorReason,
    perceive::{Perception, Presence},
    stats::{Needs, Personality},
    terrain::{JumpEnvelope, MAX_JUMP_HOPS, TerrainMap},
    time::MonoMs,
};

use super::*;

fn test_work() -> Rect {
    Rect::new(0, 0, 1920, 1040)
}

fn test_window(x: i32, y: i32) -> Rect {
    Rect::new(x, y, 192, 288)
}

fn make_ctx<'a>(
    perception: &'a Perception,
    terrain: &'a TerrainMap,
    window: Rect,
    needs: Needs,
    personality: Personality,
    do_not_disturb: bool,
) -> Context<'a> {
    Context {
        perception,
        needs,
        personality,
        age_months: 12.0,
        window,
        work: test_work(),
        scale: 1.0,
        peers: &[],
        terrain,
        support: Some(terrain.work_floor().id),
        window_terrain: true,
        do_not_disturb,
        dnd_span: None,
        jump_envelope: JumpEnvelope::default(),
        max_jump_hops: MAX_JUMP_HOPS,
        action_weights: ActionWeights::default(),
        use_fixed_action_weights: false,
        window_pass_mode: WindowPassMode::Block,
        allow_pass_without_exit: false,
        affect: Affect::default(),
    }
}

#[test]
fn stats_hooks_record_behaviors_micros_flavors_and_reset() {
    let work = test_work();
    let mut win = test_window(900, 752);
    let mut terrain = TerrainMap::default();
    terrain.rebuild(0, work, win, 1.0, &[], MonoMs(0));
    let mut perception = Perception::default();
    perception.presence = Presence::Active;
    perception.activity = 0.2;
    perception.input_available = true;
    let mut state = BehaviorState::new(Point::new(win.x, win.y), 0x1234_5678);
    let ctx = make_ctx(
        &perception,
        &terrain,
        win,
        Needs::default(),
        Personality::default(),
        false,
    );

    // 1. 物理态切换：Held -> Drop -> Idle
    state.start_drag(Some(MonoMs(100)));
    assert_eq!(state.stats_snapshot().behavior_count(Behavior::Held), 1);
    let _ = state.end_drag(Some(MonoMs(200)), 0.0, win, &terrain, 1.0);
    assert_eq!(state.stats_snapshot().behavior_count(Behavior::Drop), 1);
    state.cancel_physical(MonoMs(300));
    assert_eq!(state.stats_snapshot().behavior_count(Behavior::Idle), 1);
    assert_eq!(state.stats_snapshot().transition_count(), 3);

    // 2. 触发一次外部短动作并检查 Flavor 命中计数
    state.perform(Behavior::Stretch, MonoMs(400), &ctx);
    assert_eq!(state.stats_snapshot().behavior_count(Behavior::Stretch), 1);
    let hit = state.try_flavor(
        SpeechCue {
            reason: FlavorReason::Groom,
            chance: 1.0,
            cooldown_ms: 1000,
        },
        MonoMs(500),
        Presence::Active,
        false,
    );
    assert_eq!(hit, Some(FlavorReason::Groom));
    assert_eq!(state.stats_snapshot().flavor_count(FlavorReason::Groom), 1);
    assert_eq!(state.stats_snapshot().total_flavor_hits(), 1);

    // 3. 推进几分钟确保微动作计数递增
    perception.activity = 0.0;
    let mut now = MonoMs(1_000);
    for _ in 0..1_200 {
        now = MonoMs(now.0 + 250);
        let ctx = make_ctx(
            &perception,
            &terrain,
            win,
            Needs::default(),
            Personality::default(),
            false,
        );
        let out = state.tick(now, 250, &ctx);
        if let Some(pt) = out.move_to {
            win.x = pt.x;
            win.y = pt.y;
        }
    }
    assert!(
        state.stats_snapshot().total_micro_triggers() > 0,
        "活跃发呆数分钟内应触发至少一次微动作"
    );

    // 4. reset_stats 清零全部计数
    state.reset_stats();
    let cleared = state.stats_snapshot();
    assert_eq!(cleared.total_behavior_entries(), 0);
    assert_eq!(cleared.transition_count(), 0);
    assert_eq!(cleared.total_micro_triggers(), 0);
    assert_eq!(cleared.total_flavor_hits(), 0);
}

#[test]
fn long_run_active_micro_distribution_no_starvation_or_spam() {
    let work = test_work();
    let mut win = test_window(900, 752);
    let mut terrain = TerrainMap::default();
    terrain.rebuild(0, work, win, 1.0, &[], MonoMs(0));
    let mut perception = Perception::default();
    perception.presence = Presence::Active;
    perception.activity = 0.15;
    perception.input_available = true;
    let mut state = BehaviorState::new(Point::new(win.x, win.y), 0xA1B2_C3D4);
    state.set_wander(WanderFrequency::Normal);
    state.reset_stats();

    // 模拟 4 小时（14,400 秒，每拍 250ms，共 57,600 拍）；保持精力充沛以测活跃态微动作分布。
    const HOURS: u64 = 4;
    const DT_MS: u64 = 250;
    const TICKS: u64 = HOURS * 3600 * 1000 / DT_MS;
    let mut now = MonoMs(1_000);
    let needs = Needs {
        fatigue: 0.10,
        hunger: 0.20,
        thirst: 0.20,
        happiness: 0.75,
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
            false,
        );
        let out = state.tick(now, DT_MS, &ctx);
        if let Some(pt) = out.move_to {
            win.x = pt.x;
            win.y = pt.y;
        }
        if let Some(cue) = state.take_flavor_cue() {
            let _ = state.try_flavor(cue, now, Presence::Active, false);
        }
        // 避免长时睡眠占掉全部活跃样本：入睡超过最小睡眠时长后轻唤醒。
        if state.current == Behavior::Sleep {
            let ctx2 = make_ctx(
                &perception,
                &terrain,
                win,
                needs,
                Personality::default(),
                false,
            );
            state.wake(now, &ctx2);
        }
    }

    let snap = state.stats_snapshot();
    let total_micros = snap.total_micro_triggers();
    let micros_per_min = total_micros as f64 / (HOURS as f64 * 60.0);
    assert!(
        (0.5..=20.0).contains(&micros_per_min),
        "活跃态微动作触发频率异常：{micros_per_min:.2}/min (total={total_micros})"
    );

    // 核心活跃微动作不应饿死，且任何单个微动作不应独占超过 85% 刷屏。
    for id in [
        MicroId::EarTwitch,
        MicroId::Sneeze,
        MicroId::TailGlance,
        MicroId::HeadTilt,
        MicroId::SlowBlink,
        MicroId::PawShake,
    ] {
        let count = snap.micro_count(id);
        assert!(
            count > 0,
            "4 小时活跃模拟中微动作 {id:?} 一次未触发（饿死）"
        );
        let share = count as f64 / total_micros as f64;
        assert!(
            share < 0.85,
            "微动作 {id:?} 占比过高（{share:.2}，count={count}/{total_micros}），疑似刷屏"
        );
    }

    // 主行为应有合理的自然分布（漫步、理毛、打哈欠等均有进入）。
    assert!(snap.behavior_count(Behavior::Walk) > 0);
    assert!(snap.behavior_count(Behavior::Groom) > 0);
    assert!(snap.behavior_count(Behavior::Yawn) > 0);
    assert!(snap.total_flavor_hits() > 0);
}

#[test]
fn micro_all_includes_slow_blink_and_paw_shake_with_roundtrip() {
    assert_eq!(MicroId::ALL.len(), 13);
    for (idx, id) in MicroId::ALL.iter().enumerate() {
        assert_eq!(id.index(), idx);
        assert_eq!(MicroId::parse(id.as_str()), Some(*id));
    }
    assert!(MicroId::ALL.contains(&MicroId::SlowBlink));
    assert!(MicroId::ALL.contains(&MicroId::PawShake));

    let happy = Affect {
        joy: 0.8,
        fear: 0.0,
        anger: 0.0,
    };
    let tense = Affect {
        joy: 0.0,
        fear: 1.0,
        anger: 1.0,
    };
    for id in [MicroId::SlowBlink, MicroId::PawShake] {
        let f_happy = modulate::micro_affect_factor(happy, id);
        let f_tense = modulate::micro_affect_factor(tense, id);
        assert!(f_happy > 1.0 && f_happy <= 2.0, "{id:?} happy={f_happy}");
        assert!((0.35..1.0).contains(&f_tense), "{id:?} tense={f_tense}");
    }
}

#[test]
fn paw_shake_parse_spec_hosts_quiet_and_affect() {
    use super::{
        micro::{BlendMode, MICRO_COUNT, MicroContext, MicroGroup, MicroRunner},
        spec::{AmbientPolicy, ChannelMask},
        state::CooldownBook,
    };

    assert_eq!(MICRO_COUNT, 13);
    assert_eq!(MicroId::ALL[12], MicroId::PawShake);
    assert_eq!(MicroId::PawShake.index(), 12);
    assert_eq!(MicroId::PawShake.as_str(), "paw_shake");
    assert_eq!(MicroId::parse("paw_shake"), Some(MicroId::PawShake));
    assert_eq!(MicroId::parse("paw-shake"), Some(MicroId::PawShake));
    assert_eq!(MicroId::parse(" PAW_SHAKE "), Some(MicroId::PawShake));

    let spec = MicroId::PawShake.spec();
    assert_eq!(spec.group, MicroGroup::Detail);
    assert_eq!(spec.blend, BlendMode::Additive);
    assert!(spec.speech.is_none() && spec.allow_in_quiet);
    assert_eq!(spec.min_host_elapsed_ms, 1500);
    assert_eq!(spec.cooldown_ms, 15_000);
    assert!((spec.base_rate_per_sec - 0.04).abs() < 1e-6);
    assert_eq!(
        (
            spec.envelope.attack_ms,
            spec.envelope.hold_ms,
            spec.envelope.release_ms
        ),
        (100, 420, 160)
    );
    assert_eq!(
        spec.channels,
        ChannelMask::PAWS
            .union(ChannelMask::HEAD)
            .union(ChannelMask::BODY)
    );
    for h in [Behavior::Idle, Behavior::Watch, Behavior::Groom] {
        assert!(spec.hosts.contains(h));
    }
    for h in [Behavior::Walk, Behavior::Sleep, Behavior::Held] {
        assert!(!spec.hosts.contains(h));
    }

    let mut runner = MicroRunner::new(41);
    let mut cds = CooldownBook::new();
    let p = Personality::default();
    let n = Needs::default();
    let mut fires = 0u32;
    let mut now = 0u64;
    while now < 300_000 {
        now += 100;
        let ctx = MicroContext {
            host: Behavior::Idle,
            host_elapsed_ms: now + 5_000,
            now: MonoMs(now),
            dt_ms: 100,
            policy: AmbientPolicy::Quiet,
            personality: &p,
            needs: &n,
            age_months: 12.0,
            activity: 0.0,
            recent_pet_60s: false,
            near_window_ledge: false,
            affect: Affect::default(),
        };
        if runner.tick(&ctx, &mut cds).triggered_detail == Some(MicroId::PawShake) {
            fires += 1;
        }
    }
    assert!(fires >= 1, "安静模式下 PawShake 应允许正常触发");

    let calm = modulate::micro_affect_factor(Affect::default(), MicroId::PawShake);
    let joy = modulate::micro_affect_factor(
        Affect {
            joy: 0.9,
            ..Affect::default()
        },
        MicroId::PawShake,
    );
    let fear = modulate::micro_affect_factor(
        Affect {
            fear: 0.8,
            ..Affect::default()
        },
        MicroId::PawShake,
    );
    let anger = modulate::micro_affect_factor(
        Affect {
            anger: 0.8,
            ..Affect::default()
        },
        MicroId::PawShake,
    );
    assert_eq!(calm, 1.0);
    assert!(joy > 1.0 && joy <= 2.0, "joy={joy}");
    assert!((0.35..1.0).contains(&fear), "fear={fear}");
    assert!((0.35..1.0).contains(&anger), "anger={anger}");
}
