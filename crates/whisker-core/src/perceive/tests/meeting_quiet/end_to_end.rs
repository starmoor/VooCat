//! 会议窗口端到端静默抑制与全零动作权重槽位回归测试。

use super::{
    AmbientAction, BehaviorState, Category, Event, FlavorReason, MonoMs, Perception, Point,
    Presence, Rect, SoundCue, SoundGate, SoundGateContext, SpeechCue, UnixMs, WORK, World,
    first_sound, slot_of, win,
};

#[test]
fn meeting_window_suppresses_ambient_sound_and_flavor_end_to_end() {
    let mut w = World::new(Point::new(500, 752), Point::new(192, 288), WORK, 42);
    w.handle(Event::Tick { now: MonoMs(0) });
    let meeting = win(10, "wemeetapp.exe", "腾讯会议", Category::Comms, false);
    w.handle(Event::Windows(vec![meeting.clone()]));
    w.handle(Event::Focus {
        exe: "Chrome".into(),
        title: "Docs".into(),
        category: Category::Reading,
        pid: 99,
        rect: None,
        now: UnixMs(1_000),
    });

    // ambient_policy 为 Quiet：Walk 与 Jump 均被拦下且精确报“会议静默”；抚摸不发出 PlaySound。
    for action in [AmbientAction::Walk, AmbientAction::Jump] {
        assert_eq!(
            slot_of(&w, MonoMs(1_000), action),
            (false, "会议静默".into())
        );
    }
    let fx = w.handle(Event::Menu {
        item: 0,
        now: MonoMs(5_000),
    });
    assert_eq!(first_sound(&fx), None);

    // 全屏与会议并存时报“全屏/会议”；仅全屏时报“全屏安静”。
    let mut fs = win(11, "mpv.exe", "Movie", Category::Media, false);
    fs.fullscreen = true;
    w.handle(Event::Windows(vec![meeting.clone(), fs.clone()]));
    assert_eq!(
        slot_of(&w, MonoMs(5_500), AmbientAction::Walk),
        (false, "全屏/会议".into())
    );
    w.handle(Event::Windows(vec![fs]));
    assert_eq!(
        slot_of(&w, MonoMs(5_600), AmbientAction::Walk),
        (false, "全屏安静".into())
    );

    // 最小化会议窗后立即恢复发声与 Walk 门控。
    let mut minimized = meeting.clone();
    minimized.minimized = true;
    w.handle(Event::Windows(vec![minimized]));
    assert_ne!(
        slot_of(&w, MonoMs(6_000), AmbientAction::Walk).1,
        "会议静默"
    );
    let fx_after = w.handle(Event::Menu {
        item: 0,
        now: MonoMs(10_000),
    });
    assert_eq!(first_sound(&fx_after), Some(SoundCue::Purr));

    // SoundGate 与 BehaviorState::try_flavor 在 is_quiet() 下静默，清空后恢复。
    let mut p = Perception::new();
    p.snapshot_windows(vec![meeting]);
    let mut gate = SoundGate::new();
    let mut behavior = BehaviorState::new(Point::new(500, 752), 7);
    let cue = SpeechCue {
        reason: FlavorReason::Dropped,
        chance: 1.0,
        cooldown_ms: 0,
    };
    let qctx = |q| SoundGateContext {
        quiet: q,
        ..Default::default()
    };
    assert!(
        gate.try_emit(SoundCue::Chirp, 0.7, MonoMs(15_000), qctx(p.is_quiet()))
            .is_none()
    );
    assert_eq!(
        behavior.try_flavor(cue, MonoMs(15_000), Presence::Active, p.is_quiet()),
        None
    );

    p.snapshot_windows(vec![]);
    assert!(
        gate.try_emit(SoundCue::Chirp, 0.7, MonoMs(20_000), qctx(p.is_quiet()))
            .is_some()
    );
    assert_eq!(
        behavior.try_flavor(cue, MonoMs(20_000), Presence::Active, p.is_quiet()),
        Some(FlavorReason::Dropped)
    );
}

#[test]
fn zero_weight_ambient_slot_is_ineligible_with_none_pct() {
    use crate::behavior::{ActionWeights, Context as BehaviorContext};
    use crate::stats::{Needs, Personality};
    use crate::terrain::TerrainMap;

    let behavior = BehaviorState::new(Point::new(500, 752), 9);
    let perception = Perception::new();
    let win_rect = Rect::new(500, 752, 192, 288);
    let terrain = TerrainMap::new(0, WORK, win_rect, 1.0);
    let ctx = BehaviorContext {
        perception: &perception,
        needs: Needs::default(),
        personality: Personality::default(),
        age_months: 6.0,
        window: Rect::new(500, 752, 192, 288),
        work: WORK,
        scale: 1.0,
        peers: &[],
        terrain: &terrain,
        support: None,
        window_terrain: false,
        do_not_disturb: false,
        dnd_span: None,
        jump_envelope: Default::default(),
        max_jump_hops: 1,
        action_weights: ActionWeights {
            walk: 0.0,
            jump: 0.0,
            groom: 0.0,
            yawn: 0.0,
            idle: 0.0,
        },
        use_fixed_action_weights: true,
        window_pass_mode: Default::default(),
        allow_pass_without_exit: false,
        affect: Default::default(),
    };
    let pool = behavior.ambient_pool_status(MonoMs(1_000), &ctx);
    for slot in &pool.slots {
        if slot.action == AmbientAction::Idle {
            // 与 roll_ambient 兜底一致：全零权重时 Idle = 100%。
            assert!(slot.eligible);
            assert_eq!(slot.pct, Some(100.0));
        } else {
            assert!(!slot.eligible, "{:?} 权重为 0 时不应 eligible", slot.action);
            assert_eq!(
                slot.pct, None,
                "{:?} 权重为 0 时 pct 应为 None",
                slot.action
            );
            assert_eq!(slot.effective_weight, 0.0);
        }
    }
}
