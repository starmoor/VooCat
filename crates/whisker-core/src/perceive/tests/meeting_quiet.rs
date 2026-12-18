//! 会议期间静默单元测试：验证会议窗口规则、分类表、`Perception` 静默状态与 `World`/行为端到端抑制。

use super::*;
use crate::{
    apps::{classify, is_meeting_window},
    behavior::{AmbientAction, BehaviorState, SpeechCue},
    effect::Effect,
    event::Event,
    mind::FlavorReason,
    sound::{SoundCue, SoundGate, SoundGateContext},
    world::World,
};

const WORK: Rect = Rect::new(0, 0, 1920, 1040);

fn win(id: u64, app: &str, title: &str, category: Category, minimized: bool) -> WindowInfo {
    WindowInfo {
        id,
        pid: id as u32,
        rect: Rect::new(100, 100, 960, 640),
        title: title.into(),
        app: app.into(),
        category,
        minimized,
        fullscreen: false,
    }
}

fn first_sound(effects: &[Effect]) -> Option<SoundCue> {
    effects.iter().find_map(|e| match e {
        Effect::PlaySound { cue, .. } => Some(*cue),
        _ => None,
    })
}

fn slot_of(w: &World, now: MonoMs, action: AmbientAction) -> (bool, String) {
    let pool = w.ambient_pool_debug(now);
    let s = pool.slots.iter().find(|s| s.action == action);
    let s = s.expect("ambient slot exists");
    (s.eligible, s.reason.clone())
}

#[test]
fn is_meeting_window_matches_meetings_and_ignores_plain_chat() {
    for (app_name, title) in [
        ("wemeetapp.exe", "腾讯会议"),
        ("腾讯会议", "产品评审会议"),
        ("wemeetapp.exe", "WeMeet - 123-456-789"),
        (r"C:\Program Files\Zoom\bin\Zoom.EXE", "Zoom Meeting"),
        ("zoom.exe", "Product Webinar"),
        ("Zoom", "Team Call"),
        ("chrome.exe", "Meet - abc-defg-hij - Google Meet"),
        ("msedge.exe", "meet.google.com/abc-defg-hij"),
        ("feishu.exe", "飞书会议"),
        ("lark.exe", "Lark Meeting"),
        ("dingtalk.exe", "钉钉会议"),
        ("teams.exe", "Weekly Meeting | Microsoft Teams"),
        ("ms-teams.exe", "语音通话"),
        ("Teams", "项目会议"),
        ("chrome.exe", "Standup Call | Microsoft Teams"),
        ("chrome.exe", "Webex Meeting"),
        ("slack.exe", "研发同步 - 会议中"),
    ] {
        assert!(
            is_meeting_window(app_name, title),
            "应判定为会议: {app_name:?} / {title:?}"
        );
    }

    for (app_name, title) in [
        ("wechat.exe", "微信"),
        ("slack.exe", "#general - Slack"),
        ("feishu.exe", "飞书 - 研发群"),
        ("dingtalk.exe", "钉钉"),
        ("teams.exe", "Chat | Microsoft Teams"),
        ("ms-teams.exe", "Activity | Microsoft Teams"),
        ("chrome.exe", "Chat | Microsoft Teams"),
        ("zoom.exe", "Zoom Workplace"),
        ("zoom.exe", "  zoom workplace  "),
        ("zoom.exe", "Settings"),
        ("zoom.exe", "设置"),
        ("wemeetapp.exe", "登录"),
        ("wemeetapp.exe", "Login"),
        ("teams.exe", "Sign In"),
        ("zoom.exe", ""),
        ("wemeetapp.exe", "   "),
        ("code.exe", "meeting_notes.md - VS Code"),
    ] {
        assert!(
            !is_meeting_window(app_name, title),
            "不应误判为会议: {app_name:?} / {title:?}"
        );
    }
}

#[test]
fn classify_recognizes_zoom_and_new_teams() {
    let zoom = classify(r"C:\Users\nate\AppData\Roaming\Zoom\bin\Zoom.exe", "Zoom");
    assert_eq!(zoom, app("Zoom", Category::Comms));
    let teams = classify(r"C:\Program Files\WindowsApps\ms-teams.exe", "Chat");
    assert_eq!(teams, app("Teams", Category::Comms));
}

#[test]
fn perception_in_meeting_and_is_quiet_track_window_visibility() {
    let mut p = Perception::new();
    let mut out = Vec::new();
    let vscode = app("VS Code", Category::Work);
    p.focus_changed(&vscode, "main.rs", UnixMs(1_000), &mut out);

    // 非全屏、非前台的可见会议窗应触发静默，且不改变 has_fullscreen。
    let code_w = win(1, "code.exe", "main.rs - VS Code", Category::Work, false);
    let zoom_w = win(2, "zoom.exe", "Zoom Meeting", Category::Comms, false);
    p.snapshot_windows(vec![code_w, zoom_w]);
    assert!(p.in_meeting() && p.is_quiet() && !p.has_fullscreen());

    // 最小化后立即恢复。
    let min_w = win(2, "zoom.exe", "Zoom Meeting", Category::Comms, true);
    p.snapshot_windows(vec![min_w]);
    assert!(!p.in_meeting() && !p.is_quiet());

    // System 类目窗口不触发会议静默。
    let sys_w = win(3, "explorer.exe", "Zoom Meeting", Category::System, false);
    p.snapshot_windows(vec![sys_w]);
    assert!(!p.in_meeting() && !p.is_quiet());

    // 移除窗口后保持非静默；仅全屏非会议窗时 has_fullscreen 与 is_quiet 为真。
    p.snapshot_windows(vec![]);
    assert!(!p.in_meeting() && !p.is_quiet());
    let mut fs = win(4, "mpv.exe", "Movie", Category::Media, false);
    fs.fullscreen = true;
    p.snapshot_windows(vec![fs]);
    assert!(p.has_fullscreen() && !p.in_meeting() && p.is_quiet());
}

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
