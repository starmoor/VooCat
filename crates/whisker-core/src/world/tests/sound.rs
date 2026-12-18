//! `World` 语义声音事件发出、静默门控（全屏/免打扰/密码框）与冷却节流单元测试。

use super::{
    terrain_jump::{WORK, make_win},
    *,
};
use crate::{
    apps::Category,
    mind::{Reminder, ReminderSchedule},
    onboard::OnboardInput,
    sound::SoundCue,
};

fn sound_cues(effects: &[Effect]) -> Vec<SoundCue> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::PlaySound { cue, .. } => Some(*cue),
            _ => None,
        })
        .collect()
}

fn new_world() -> World {
    let mut w = World::new(Point::new(500, 752), Point::new(192, 288), WORK, 42);
    w.handle(Event::Tick { now: MonoMs(0) });
    w
}

#[test]
fn sound_muted_under_fullscreen_quiet_dnd_and_password_focus() {
    // 1) 全屏应用（Quiet）下，日常抚摸不得发出任何 PlaySound。
    let mut w = new_world();
    let mut fs = make_win(1, 10, WORK);
    fs.fullscreen = true;
    w.handle(Event::Windows(vec![fs]));
    let fx = w.handle(Event::Menu {
        item: 0, // Action::Pet
        now: MonoMs(5_000),
    });
    assert!(sound_cues(&fx).is_empty(), "全屏 Quiet 下必须零发出");

    // 退出全屏后立刻恢复发出 Purr。
    w.handle(Event::Windows(vec![]));
    let fx = w.handle(Event::Menu {
        item: 0,
        now: MonoMs(10_000),
    });
    assert_eq!(sound_cues(&fx), vec![SoundCue::Purr]);

    // 2) 免打扰模式下必须零发出。
    w.set_do_not_disturb(true);
    let fx = w.handle(Event::Menu {
        item: 0,
        now: MonoMs(20_000),
    });
    assert!(sound_cues(&fx).is_empty(), "免打扰下必须零发出");
    w.set_do_not_disturb(false);

    // 3) 密码框聚焦期间必须零发出。
    w.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(25_000),
    });
    let fx = w.handle(Event::Action(Action::Pet));
    assert!(sound_cues(&fx).is_empty(), "密码框聚焦期间必须零发出");
}

#[test]
fn onboard_nameplate_emits_engrave_and_erase_even_in_quiet_but_respects_dnd() {
    let mut w = new_world();
    // 即使背景存在全屏窗，首次开箱铭牌刻字与退格仍可发声。
    let mut fs = make_win(1, 10, WORK);
    fs.fullscreen = true;
    w.handle(Event::Windows(vec![fs]));
    w.handle(Event::OnboardStart {
        act: OnboardAct::Nameplate,
        replay: false,
        name: String::new(),
        now: MonoMs(1_000),
    });
    w.handle(Event::OnboardInput {
        input: OnboardInput::FocusNameplate,
    });

    w.handle(Event::Tick { now: MonoMs(1_100) });
    let add_fx = w.handle(Event::OnboardInput {
        input: OnboardInput::SetNameText {
            text: "小橘".into(),
            error_line: None,
        },
    });
    assert_eq!(sound_cues(&add_fx), vec![SoundCue::EngraveTick]);

    w.handle(Event::Tick { now: MonoMs(1_200) });
    let del_fx = w.handle(Event::OnboardInput {
        input: OnboardInput::SetNameText {
            text: "小".into(),
            error_line: None,
        },
    });
    assert_eq!(sound_cues(&del_fx), vec![SoundCue::EraseTick]);

    // 免打扰开启时，即便在开箱铭牌中也不发声。
    w.set_do_not_disturb(true);
    w.handle(Event::Tick { now: MonoMs(1_400) });
    let muted_fx = w.handle(Event::OnboardInput {
        input: OnboardInput::SetNameText {
            text: "小橘".into(),
            error_line: None,
        },
    });
    assert!(sound_cues(&muted_fx).is_empty());
}

#[test]
fn world_emits_pet_type_yawn_land_and_reminder_sounds_with_cooldowns() {
    let mut w = new_world();

    // 1) 抚摸发出 Purr，且 3 秒冷却内连续抚摸不刷屏。
    let fx1 = w.handle(Event::Menu {
        item: 0,
        now: MonoMs(1_000),
    });
    assert_eq!(sound_cues(&fx1), vec![SoundCue::Purr]);
    let fx2 = w.handle(Event::Menu {
        item: 0,
        now: MonoMs(2_000),
    });
    assert!(sound_cues(&fx2).is_empty(), "Purr 冷却期内不应重复触发");
    let fx3 = w.handle(Event::Menu {
        item: 0,
        now: MonoMs(4_100),
    });
    assert_eq!(sound_cues(&fx3), vec![SoundCue::Purr]);

    // 2) 打哈欠动作发出 Yawn。
    let yawn_fx = w.handle(Event::Perform {
        behavior: Behavior::Yawn,
        now: MonoMs(5_000),
    });
    assert_eq!(sound_cues(&yawn_fx), vec![SoundCue::Yawn]);

    // 3) 敲键盘动作以低音量发出 KeyTap。
    w.handle(Event::Perform {
        behavior: Behavior::Type,
        now: MonoMs(6_000),
    });
    let mut saw_key_tap = false;
    for step in 1..=30 {
        let fx = w.handle(Event::Tick {
            now: MonoMs(6_000 + step * 50),
        });
        for e in fx {
            if let Effect::PlaySound {
                cue: SoundCue::KeyTap,
                gain,
            } = e
            {
                assert!(gain <= 0.45, "KeyTap 应保持低音量，实际 gain={gain}");
                saw_key_tap = true;
            }
        }
    }
    assert!(saw_key_tap, "敲键盘期间应发出 KeyTap");

    // 4) 拖到空中松手下落落地发出 Land。
    w.handle(Event::DragStart {
        pos: Point::new(596, 860),
    });
    w.handle(Event::DragDelta { dx: 0, dy: -320 });
    w.handle(Event::DragEnd);
    let mut saw_land = false;
    for step in 1..=80 {
        let fx = w.handle(Event::Tick {
            now: MonoMs(8_000 + step * 16),
        });
        if sound_cues(&fx).contains(&SoundCue::Land) {
            saw_land = true;
            break;
        }
    }
    assert!(saw_land, "空中松手落地应发出 Land");

    // 等落地缓冲结束回到 Idle，再跳上窗顶验证起跳发出 Jump。
    for step in 1..=20 {
        w.handle(Event::Tick {
            now: MonoMs(10_000 + step * 16),
        });
    }
    let target = Rect::new(700, 820, 420, 220);
    w.handle(Event::Windows(vec![make_win(2, 20, target)]));
    w.handle(Event::Tick {
        now: MonoMs(11_000),
    });
    w.request_jump_highest(MonoMs(11_050))
        .expect("应可起跳至目标窗顶");
    let mut saw_jump = false;
    for step in 1..=240 {
        let fx = w.handle(Event::Tick {
            now: MonoMs(11_050 + step * 16),
        });
        if sound_cues(&fx).contains(&SoundCue::Jump) {
            saw_jump = true;
            break;
        }
    }
    assert!(saw_jump, "跳上窗顶起跳应发出 Jump");
    w.handle(Event::Windows(vec![]));

    // 6) 到点提醒发出 Chime。
    let due_unix = UnixMs(1_700_000_000_000);
    w.handle(Event::Focus {
        exe: "code.exe".into(),
        title: "editor".into(),
        category: Category::Work,
        rect: None,
        pid: 10,
        now: due_unix,
    });
    w.handle(Event::Reminders(vec![
        Reminder::with_schedule(
            "r1".into(),
            "起来活动一下".into(),
            ReminderSchedule::Interval {
                every_ms: 1_000,
                from_secs: 0,
                to_secs: 86_400,
            },
        )
        .with_state(Some(due_unix.0), None),
    ]));
    // 第一次 Observe 锚定提醒起点（可能先说早上好），10 分钟后第二次 Observe 触发到点提醒。
    let _ = w.handle(Event::Observe {
        now: due_unix,
        mono: MonoMs(15_000),
        idle_ms: 0,
        offset_secs: 8 * 3600,
    });
    let rem_fx = w.handle(Event::Observe {
        now: UnixMs(due_unix.0 + 600_000),
        mono: MonoMs(615_000),
        idle_ms: 0,
        offset_secs: 8 * 3600,
    });
    assert!(
        sound_cues(&rem_fx).contains(&SoundCue::Chime),
        "到点提醒应发出 Chime，实际={:?}",
        sound_cues(&rem_fx)
    );
}
