//! 零食投喂状态机、氛围情绪粒子推导与领养纪念日/节假日/久坐深夜关怀引擎的确定性单元测试。

use crate::{
    apps::Category,
    behavior::Behavior,
    effect::Effect,
    event::{Event, PeekBoxCommand, TreatKind},
    geom::{Point, Rect},
    mind::Reason,
    onboard::OnboardAct,
    perceive::WindowInfo,
    sound::SoundCue,
    stage_prop::{PropKind, PropPhase},
    stats::Action,
    time::{LocalDay, MonoMs},
    world::{
        AmbientMoodKind, CARE_ALL_NIGHTER_COOLDOWN_MS, CARE_BEDTIME_COOLDOWN_MS,
        CARE_LATE_NIGHT_ACTIVE_MINS, CARE_NUDGE_COOLDOWN_MS, CARE_SEDENTARY_THRESHOLD_MINS,
        CareNudgeEngine, CareNudgeInput, CareNudgeKind, CareQuietGates, CareTone, HolidayKind,
        NightOwlConfig, NightOwlTier, TREAT_AFTERGLOW_MS, TREAT_FISH_DURATION_MS,
        TREAT_MUNCH_INTERVAL_MS, TREAT_TUBE_DURATION_MS, World, classify_night_owl,
    },
};

fn test_world() -> World {
    let work = Rect::new(0, 0, 1920, 1080);
    let size = Point::new(220, 220);
    let pos = Point::new(900, 1080 - 220);
    let mut w = World::new(pos, size, work, 2026_0930);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

fn fullscreen_window() -> WindowInfo {
    WindowInfo {
        id: 77,
        pid: 777,
        app: "game.exe".into(),
        title: "Full".into(),
        category: Category::Game,
        rect: Rect::new(0, 0, 1920, 1080),
        fullscreen: true,
        minimized: false,
    }
}

#[test]
fn feed_treat_fish_and_tube_drive_props_munch_stats_and_smooth_exit() {
    let mut w = test_world();
    let before = w.needs();
    let before_joy = w.affect().joy;

    let fx = w.handle(Event::FeedTreat(TreatKind::Fish));
    assert!(w.treat_active());
    assert_eq!(w.treat_status().kind, Some(TreatKind::Fish));
    assert_eq!(w.treat_status().fed_count, 1);
    assert_eq!(w.treat_status().remaining_ms, TREAT_FISH_DURATION_MS);

    // 饱腹（饥饿下降）、开心与瞬时 Joy 均提升。
    let after = w.needs();
    assert!(after.hunger < before.hunger, "投喂小鱼干应降低饥饿度");
    assert!(after.happiness > before.happiness, "投喂小鱼干应提升开心值");
    assert!(w.affect().joy > before_joy, "投喂小鱼干应注入正向 Joy");

    // 立刻触发 SoundCue::Munch 与满足台词信号。
    assert!(
        fx.iter().any(|e| matches!(
            e,
            Effect::PlaySound {
                cue: SoundCue::Munch,
                ..
            }
        )),
        "投喂开始应播放 SoundCue::Munch"
    );
    assert!(
        fx.iter().any(|e| matches!(
            e,
            Effect::Speak {
                reason: Reason::Petted {
                    action: Action::Snack
                },
                ..
            }
        )),
        "投喂开始应触发满足台词信号"
    );

    // 推帧后 RigPose 挂载 TreatFish 道具，且中途按节拍再次播放咀嚼音。
    let mut t = 1_000u64;
    let mut second_munch = false;
    for _ in 0..16 {
        t += 100;
        let step_fx = w.handle(Event::Tick { now: MonoMs(t) });
        if step_fx.iter().any(|e| {
            matches!(
                e,
                Effect::PlaySound {
                    cue: SoundCue::Munch,
                    ..
                }
            )
        }) {
            second_munch = true;
        }
    }
    assert!(
        second_munch,
        "超过 {TREAT_MUNCH_INTERVAL_MS}ms 后应再次播放节拍咀嚼音"
    );
    let rig = w.rig_pose(MonoMs(t));
    assert_eq!(
        rig.stage_prop.map(|sp| sp.kind),
        Some(PropKind::TreatFish),
        "RigPose 应挂载 PropKind::TreatFish"
    );

    // 跑满演出时长后自然结束，并进入平滑 Exiting 退场阶段。
    while w.treat_active() {
        t += 100;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert!(!w.treat_active());
    let exiting = w.rig_pose(MonoMs(t)).stage_prop;
    assert!(
        matches!(
            exiting,
            Some(sp) if sp.kind == PropKind::TreatFish && matches!(sp.phase, PropPhase::Exiting(_))
        ),
        "结束后道具应进入平滑退场而非瞬闪消失：{exiting:?}"
    );
    // 再推进 300ms 后完全撤场。
    t += 150;
    w.handle(Event::Tick { now: MonoMs(t) });
    t += 150;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert!(w.rig_pose(MonoMs(t)).stage_prop.is_none());

    // 再投喂猫条，验证 PropKind::TreatTube、4.2s 时长与急切喵嗷/吧唧交替音效。
    let fx_tube = w.handle(Event::FeedTreat(TreatKind::Tube));
    assert!(w.treat_active());
    assert_eq!(w.treat_status().kind, Some(TreatKind::Tube));
    assert_eq!(w.treat_status().remaining_ms, TREAT_TUBE_DURATION_MS);
    assert_eq!(w.treat_status().fed_count, 2);
    assert!(fx_tube.iter().any(|e| matches!(
        e,
        Effect::PlaySound {
            cue: SoundCue::TreatMeow,
            ..
        }
    )));
    t += 200;
    w.handle(Event::Tick { now: MonoMs(t) });
    assert_eq!(
        w.rig_pose(MonoMs(t)).stage_prop.map(|sp| sp.kind),
        Some(PropKind::TreatTube)
    );
}

#[test]
fn feed_treat_respects_all_safety_gates() {
    // 1. 密码框聚焦期间拒绝投喂，且已激活投喂在密码框聚焦时立即安全退出。
    let mut w = test_world();
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(1_500),
    });
    assert!(w.handle(Event::FeedTreat(TreatKind::Fish)).is_empty());
    assert!(!w.treat_active());

    // 取消密码框并等捂眼收起后可投喂；再次密码框聚焦立即退出。
    w.handle(Event::PasswordFocus {
        focused: false,
        now: MonoMs(2_000),
    });
    for step in 1..=20 {
        w.handle(Event::Tick {
            now: MonoMs(2_000 + step * 100),
        });
    }
    w.handle(Event::FeedTreat(TreatKind::Tube));
    assert!(w.treat_active());
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(4_200),
    });
    assert!(!w.treat_active());

    // 2. 被拎起（Held）期间拒绝投喂，拖拽开始也会中止正在进行的投喂。
    let mut w = test_world();
    w.handle(Event::FeedTreat(TreatKind::Fish));
    assert!(w.treat_active());
    w.handle(Event::DragStart {
        pos: Point::new(960, 960),
    });
    assert!(!w.treat_active());
    assert!(w.handle(Event::FeedTreat(TreatKind::Fish)).is_empty());
    assert!(!w.treat_active());

    // 3. 开箱与退场期间均拒绝投喂。
    let mut w = test_world();
    w.handle(Event::OnboardStart {
        act: OnboardAct::Package,
        replay: true,
        name: "团子".into(),
        now: MonoMs(2_000),
    });
    assert!(w.handle(Event::FeedTreat(TreatKind::Fish)).is_empty());
    assert!(!w.treat_active());

    let mut w = test_world();
    w.handle(Event::RequestQuit {
        reason: "test".into(),
        now: MonoMs(2_000),
    });
    assert!(w.handle(Event::FeedTreat(TreatKind::Tube)).is_empty());
    assert!(!w.treat_active());

    // 4. 睡眠中拒绝投喂。
    let mut w = test_world();
    w.with_behavior(|b, ctx| b.force_behavior_for_test(Behavior::Sleep, MonoMs(1_200), ctx));
    assert!(w.handle(Event::FeedTreat(TreatKind::Fish)).is_empty());
    assert!(!w.treat_active());
}

#[test]
fn ambient_mood_state_derives_all_four_kinds_and_enforces_suppression_gates() {
    let mut w = test_world();
    // 调低初始默认开心度，让昼夜氛围可清晰测试。
    let mut n = w.needs();
    n.happiness = 50.0;
    w.stats.restore_needs(n);

    // 1. 白天中性（14:00）无高愉悦 -> None。
    w.handle(Event::LocalHour { hour: 14 });
    assert_eq!(w.ambient_mood_state(MonoMs(5_000)), None);

    // 2. 清晨（06:00..09:00）-> MorningGlow。
    w.handle(Event::LocalHour { hour: 7 });
    let morning = w
        .ambient_mood_state(MonoMs(5_500))
        .expect("清晨应推导 MorningGlow");
    assert_eq!(morning.kind, AmbientMoodKind::MorningGlow);
    assert!((0.0..=1.0).contains(&morning.intensity));
    assert!((morning.phase_sec - 5.5).abs() < 1e-3);

    // 3. 深夜（22:00..05:00）-> NightMoon（克制强度）。
    w.handle(Event::LocalHour { hour: 23 });
    let night = w
        .ambient_mood_state(MonoMs(6_000))
        .expect("深夜应推导 NightMoon");
    assert_eq!(night.kind, AmbientMoodKind::NightMoon);
    assert!(night.intensity > 0.0 && night.intensity <= 0.55);

    w.handle(Event::LocalHour { hour: 3 });
    assert_eq!(
        w.ambient_mood_state(MonoMs(6_200)).map(|s| s.kind),
        Some(AmbientMoodKind::NightMoon)
    );

    // 4. 踩奶 / 投喂余韵 -> HappyHearts（优先级高于昼夜）。
    w.with_behavior(|b, ctx| b.force_behavior_for_test(Behavior::Knead, MonoMs(6_300), ctx));
    assert_eq!(
        w.ambient_mood_state(MonoMs(6_400)).map(|s| s.kind),
        Some(AmbientMoodKind::HappyHearts)
    );
    w.with_behavior(|b, ctx| b.force_behavior_for_test(Behavior::Idle, MonoMs(6_500), ctx));
    w.handle(Event::LocalHour { hour: 14 });
    w.handle(Event::FeedTreat(TreatKind::Fish));
    assert_eq!(
        w.ambient_mood_state(MonoMs(6_600)).map(|s| s.kind),
        Some(AmbientMoodKind::HappyHearts)
    );
    // 投喂余韵超时后回落。
    let mut t = 1_000u64;
    while w.treat_active() {
        t += 200;
        w.handle(Event::Tick { now: MonoMs(t) });
    }
    assert_eq!(
        w.ambient_mood_state(MonoMs(t + 1_000)).map(|s| s.kind),
        Some(AmbientMoodKind::HappyHearts)
    );
    // 压低情绪并越过余韵窗口后不再发爱心。
    let mut calm = w.needs();
    calm.happiness = 50.0;
    w.stats.restore_needs(calm);
    w.handle(Event::Tick {
        now: MonoMs(t + TREAT_AFTERGLOW_MS + 600_000),
    });
    assert_eq!(
        w.ambient_mood_state(MonoMs(t + TREAT_AFTERGLOW_MS + 600_000)),
        None
    );

    // 5. 睡眠 -> SleepZzz（最高优先级）。
    w.with_behavior(|b, ctx| b.force_behavior_for_test(Behavior::Sleep, MonoMs(800_000), ctx));
    assert_eq!(
        w.ambient_mood_state(MonoMs(t + TREAT_AFTERGLOW_MS + 600_100))
            .map(|s| s.kind),
        Some(AmbientMoodKind::SleepZzz)
    );

    // 6. 八大严格静默门控：全屏 / 密码框 / 捂眼 / 勿扰 / 开箱 / 退场 / laser / peek_box 一律 None。
    // 全屏
    w.handle(Event::Windows(vec![fullscreen_window()]));
    assert_eq!(w.ambient_mood_state(MonoMs(900_000)), None);
    w.handle(Event::Windows(vec![]));
    assert!(w.ambient_mood_state(MonoMs(900_100)).is_some());

    // 勿扰
    w.set_do_not_disturb(true);
    assert_eq!(w.ambient_mood_state(MonoMs(900_200)), None);
    w.set_do_not_disturb(false);
    assert!(w.ambient_mood_state(MonoMs(900_300)).is_some());

    // 密码框与捂眼
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(900_400),
    });
    assert_eq!(w.ambient_mood_state(MonoMs(900_400)), None);

    // 激光逗猫
    let mut w_laser = test_world();
    w_laser.handle(Event::LocalHour { hour: 23 });
    assert!(w_laser.ambient_mood_state(MonoMs(2_000)).is_some());
    w_laser.handle(Event::LaserMode(true));
    assert!(w_laser.laser_active());
    assert_eq!(w_laser.ambient_mood_state(MonoMs(2_100)), None);

    // 纸箱躲猫猫
    let mut w_pb = test_world();
    w_pb.handle(Event::LocalHour { hour: 7 });
    assert!(w_pb.ambient_mood_state(MonoMs(2_000)).is_some());
    w_pb.handle(Event::PeekBox(PeekBoxCommand::Start));
    assert!(w_pb.peek_box_active());
    assert_eq!(w_pb.ambient_mood_state(MonoMs(2_100)), None);

    // 开箱与退场
    let mut w_ob = test_world();
    w_ob.handle(Event::LocalHour { hour: 7 });
    w_ob.handle(Event::OnboardStart {
        act: OnboardAct::Package,
        replay: true,
        name: "团子".into(),
        now: MonoMs(2_000),
    });
    assert_eq!(w_ob.ambient_mood_state(MonoMs(2_100)), None);

    let mut w_dep = test_world();
    w_dep.handle(Event::LocalHour { hour: 7 });
    w_dep.handle(Event::RequestQuit {
        reason: "bye".into(),
        now: MonoMs(2_000),
    });
    assert_eq!(w_dep.ambient_mood_state(MonoMs(2_100)), None);
}

#[test]
fn care_nudge_handles_anniversaries_holidays_and_daily_dedup() {
    let mut engine = CareNudgeEngine::new();
    let adopted = LocalDay(20_250_301);

    // 领养满 30 天（2025-03-31）触发满月彩蛋，同日二次评估不再重复。
    let full_month = engine.evaluate(CareNudgeInput {
        today: LocalDay(20_250_331),
        local_hour: 10,
        local_minute: 15,
        adopted_day: Some(adopted),
        continuous_active_mins: 20,
        now: MonoMs(10_000),
        gates: CareQuietGates::default(),
    });
    assert_eq!(
        full_month.map(|n| n.kind),
        Some(CareNudgeKind::AdoptionMonthAnniversary)
    );
    assert_eq!(
        engine.evaluate(CareNudgeInput {
            today: LocalDay(20_250_331),
            local_hour: 15,
            local_minute: 0,
            adopted_day: Some(adopted),
            continuous_active_mins: 20,
            now: MonoMs(20_000),
            gates: CareQuietGates::default(),
        }),
        None,
        "同一天纪念日彩蛋最多触发一次"
    );

    // 领养整一周年（2026-03-01）触发周年纪念彩蛋。
    let one_year = engine.evaluate(CareNudgeInput {
        today: LocalDay(20_260_301),
        local_hour: 9,
        local_minute: 30,
        adopted_day: Some(adopted),
        continuous_active_mins: 10,
        now: MonoMs(30_000),
        gates: CareQuietGates::default(),
    });
    assert_eq!(
        one_year.map(|n| n.kind),
        Some(CareNudgeKind::AdoptionYearAnniversary { years: 1 })
    );

    // 固定节假日（元旦 1/1、情人节 2/14、儿童节 6/1、圣诞节 12/25）各自触发一次。
    let holidays = [
        (LocalDay(20_260_101), HolidayKind::NewYear),
        (LocalDay(20_260_214), HolidayKind::ValentinesDay),
        (LocalDay(20_260_601), HolidayKind::ChildrensDay),
        (LocalDay(20_261_225), HolidayKind::Christmas),
    ];
    for (i, (day, expected)) in holidays.into_iter().enumerate() {
        let mut e = CareNudgeEngine::new();
        let nudge = e.evaluate(CareNudgeInput {
            today: day,
            local_hour: 11,
            local_minute: 0,
            adopted_day: Some(adopted),
            continuous_active_mins: 5,
            now: MonoMs(1_000 + i as u64 * 1_000),
            gates: CareQuietGates::default(),
        });
        assert_eq!(
            nudge.map(|n| n.kind),
            Some(CareNudgeKind::Holiday(expected))
        );
        // 同一天再次评估被去重。
        assert_eq!(
            e.evaluate(CareNudgeInput {
                today: day,
                local_hour: 16,
                local_minute: 0,
                adopted_day: Some(adopted),
                continuous_active_mins: 5,
                now: MonoMs(5_000 + i as u64 * 1_000),
                gates: CareQuietGates::default(),
            }),
            None
        );
    }
}

#[test]
fn care_nudge_handles_sedentary_late_night_cooldown_and_quiet_gates() {
    let mut engine = CareNudgeEngine::new();
    let ordinary_day = LocalDay(20_260_415);

    // 1. 连续工作 89 分钟未达阈值 -> None。
    assert_eq!(
        engine.evaluate(CareNudgeInput {
            today: ordinary_day,
            local_hour: 15,
            local_minute: 0,
            adopted_day: None,
            continuous_active_mins: CARE_SEDENTARY_THRESHOLD_MINS - 1,
            now: MonoMs(10_000),
            gates: CareQuietGates::default(),
        }),
        None
    );

    // 2. 五类静默门控全部拦截且不消耗冷却计时。
    let gate_cases = [
        CareQuietGates {
            fullscreen: true,
            ..Default::default()
        },
        CareQuietGates {
            meeting: true,
            ..Default::default()
        },
        CareQuietGates {
            pomodoro_quiet_focus: true,
            ..Default::default()
        },
        CareQuietGates {
            do_not_disturb: true,
            ..Default::default()
        },
        CareQuietGates {
            password_focus: true,
            ..Default::default()
        },
    ];
    for gates in gate_cases {
        assert_eq!(
            engine.evaluate(CareNudgeInput {
                today: ordinary_day,
                local_hour: 23,
                local_minute: 45,
                adopted_day: None,
                continuous_active_mins: CARE_SEDENTARY_THRESHOLD_MINS + 30,
                now: MonoMs(20_000),
                gates,
            }),
            None,
            "静默门控 {gates:?} 下必须保持静默"
        );
    }
    assert_eq!(engine.last_care_at(), None);

    // 3. 门控解除后，连续专注满 90 分钟弹出久坐喝水/拉伸关怀。
    let sedentary = engine.evaluate(CareNudgeInput {
        today: ordinary_day,
        local_hour: 15,
        local_minute: 30,
        adopted_day: None,
        continuous_active_mins: CARE_SEDENTARY_THRESHOLD_MINS,
        now: MonoMs(100_000),
        gates: CareQuietGates::default(),
    });
    assert_eq!(
        sedentary.map(|n| n.kind),
        Some(CareNudgeKind::SedentaryBreak)
    );

    // 4. 60 分钟长冷却内即便进入深夜也不刷屏。
    assert_eq!(
        engine.evaluate(CareNudgeInput {
            today: ordinary_day,
            local_hour: 23,
            local_minute: 45,
            adopted_day: None,
            continuous_active_mins: CARE_SEDENTARY_THRESHOLD_MINS + 40,
            now: MonoMs(100_000 + CARE_NUDGE_COOLDOWN_MS - 1),
            gates: CareQuietGates::default(),
        }),
        None
    );

    // 5. 冷却满 60 分钟后，深夜（23:30+ 或 <04:00）高频活动触发早睡关怀。
    let late = engine.evaluate(CareNudgeInput {
        today: ordinary_day,
        local_hour: 23,
        local_minute: 30,
        adopted_day: None,
        continuous_active_mins: CARE_LATE_NIGHT_ACTIVE_MINS,
        now: MonoMs(100_000 + CARE_NUDGE_COOLDOWN_MS),
        gates: CareQuietGates::default(),
    });
    assert_eq!(late.map(|n| n.kind), Some(CareNudgeKind::LateNightRest));

    // 6. 凌晨 02:10 冷却再次满 60 分钟后升级为通宵守护档，且 World::care_quiet_gates 同步反映全屏/勿扰/密码框。
    let late2 = engine.evaluate(CareNudgeInput {
        today: LocalDay(20_260_416),
        local_hour: 2,
        local_minute: 10,
        adopted_day: None,
        continuous_active_mins: CARE_LATE_NIGHT_ACTIVE_MINS,
        now: MonoMs(100_000 + 2 * CARE_NUDGE_COOLDOWN_MS),
        gates: CareQuietGates::default(),
    });
    assert_eq!(late2.map(|n| n.kind), Some(CareNudgeKind::AllNighterGuard));

    let mut w = test_world();
    assert!(!w.care_quiet_gates().is_quiet());
    w.set_do_not_disturb(true);
    assert!(w.care_quiet_gates().do_not_disturb);
    assert!(w.care_quiet_gates().is_quiet());
}

#[test]
fn night_owl_tiers_caps_cross_midnight_and_tone_tuning() {
    assert_eq!(classify_night_owl(23, 29, Some((23, 30))), None);
    assert_eq!(
        classify_night_owl(23, 30, Some((23, 30))),
        Some(NightOwlTier::Bedtime)
    );
    assert_eq!(
        classify_night_owl(1, 59, Some((23, 30))),
        Some(NightOwlTier::Bedtime)
    );
    assert_eq!(
        classify_night_owl(2, 0, Some((23, 30))),
        Some(NightOwlTier::AllNighter)
    );
    assert_eq!(
        classify_night_owl(5, 30, Some((23, 30))),
        Some(NightOwlTier::AllNighter)
    );
    assert_eq!(classify_night_owl(5, 31, Some((23, 30))), None);
    assert_eq!(classify_night_owl(23, 45, None), None);
    assert_eq!(classify_night_owl(0, 29, Some((0, 30))), None);
    assert_eq!(
        classify_night_owl(0, 30, Some((0, 30))),
        Some(NightOwlTier::Bedtime)
    );

    let mut engine = CareNudgeEngine::new();
    let cfg = NightOwlConfig {
        bedtime: Some((23, 0)),
        tone: CareTone::Clingy,
        mood_score: 0.3,
    };
    let (d1, d2) = (LocalDay(20_260_510), LocalDay(20_260_511));
    let inp = |today, h, m, mins, now| CareNudgeInput {
        today,
        local_hour: h,
        local_minute: m,
        adopted_day: None,
        continuous_active_mins: mins,
        now: MonoMs(now),
        gates: CareQuietGates::default(),
    };
    let b1 = engine
        .evaluate_with_night_owl(inp(d1, 23, 10, CARE_LATE_NIGHT_ACTIVE_MINS, 10_000), cfg)
        .expect("首次熬夜应触发");
    assert_eq!(b1.kind, CareNudgeKind::LateNightRest);
    assert!(b1.message.contains("心疼"), "{}", b1.message);
    assert_eq!(engine.bedtime_count(), 1);

    let t2 = 10_000 + CARE_NUDGE_COOLDOWN_MS;
    assert_eq!(
        engine
            .evaluate_with_night_owl(inp(d2, 0, 20, 30, t2), cfg)
            .map(|n| n.kind),
        Some(CareNudgeKind::LateNightRest)
    );
    assert_eq!(engine.bedtime_count(), 2);
    assert!(
        engine
            .evaluate_with_night_owl(inp(d2, 1, 30, 90, t2 + CARE_NUDGE_COOLDOWN_MS), cfg)
            .is_none()
    );

    let t_an1 = t2 + CARE_BEDTIME_COOLDOWN_MS + 10_000;
    let an1 = engine
        .evaluate_with_night_owl(inp(d2, 2, 15, 90, t_an1), cfg)
        .expect("进入凌晨深水区应触发通宵守护档");
    assert_eq!(an1.kind, CareNudgeKind::AllNighterGuard);
    assert_eq!(engine.all_nighter_count(), 1);
    assert!(
        engine
            .evaluate_with_night_owl(
                inp(d2, 3, 0, 120, t_an1 + CARE_ALL_NIGHTER_COOLDOWN_MS - 1),
                cfg
            )
            .is_none()
    );
}
