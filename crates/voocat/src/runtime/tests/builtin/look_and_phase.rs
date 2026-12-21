//! 默认台词停用覆盖、配色包换色容错、重载清队列与昼夜时段语气测试。

use std::{sync::mpsc, time::Duration};

use serde_json::json;
use whisker_core::{
    effect::Effect,
    mind::{Back, Reason},
};
use whisker_mod::ModHost;
use whisker_render::cat::Look;

use super::{
    back_at_lunch, clear_bubble, instance, instance_from, mods_dir, pin_local, with_bundled,
    write_mod,
};
use crate::runtime::{
    brain::Memory,
    control::{Control, handle},
    mods::Mods,
};

const GOOD_LOOK: (&str, &str) = (
    "permissions = [\"appearance\"]\n",
    r##"
    voocat.look { fur = "#5b5f7a", eye = "#f4d35e" }
    voocat.tool { name = "ping", description = "在不在", run = function() end }
    "##,
);
const BAD_LOOK: (&str, &str) = (
    "permissions = [\"appearance\"]\n",
    r##"
    voocat.look { tail = "#000000", fur = "不是颜色" }
    voocat.tool { name = "ping", description = "在不在", run = function() end }
    "##,
);

#[test]
fn a_marker_file_mutes_the_lines_and_a_mod_on_disk_replaces_them() {
    let root = mods_dir("pause");
    let (mut app, rx) = instance_from(&root);
    back_at_lunch(&mut app, &rx);
    assert!(app.world.speech(app.clock.mono()).is_some(), "内置台词该在");
    // 停用内置的：记号文件放下去，重载，猫就只剩动作。
    ModHost::set_disabled(&root, "default-lines", true).unwrap();
    assert_eq!(handle(&mut app, Control::ModReload)["ok"], true);
    assert_eq!(app.mods.active_count(), 0);
    let listed = handle(&mut app, Control::ModList);
    assert_eq!(listed["paused"], json!(["default-lines"]));
    assert_eq!(listed["mods"], json!([]));
    clear_bubble(&mut app);
    back_at_lunch(&mut app, &rx);
    assert_eq!(app.world.speech(app.clock.mono()), None);
    // 恢复。
    ModHost::set_disabled(&root, "default-lines", false).unwrap();
    handle(&mut app, Control::ModReload);
    assert_eq!(app.mods.active_count(), 1);
    // 用户放一个同 id 的 mod，盘上的压过内置的。
    write_mod(
        &root,
        "default-lines",
        "permissions = [\"speak\"]\n",
        r#"voocat.on("speech", function() return "我自己写的" end)"#,
    );
    handle(&mut app, Control::ModReload);
    assert_eq!(app.mods.active_count(), 1);
    // 直接问钩子：心思刚说过话，还在冷却期，走完整主循环要等 45 秒。
    clear_bubble(&mut app);
    let line = app.mod_speech(
        &Reason::Returned {
            minutes: 95,
            back: Back::Lunch,
        },
        "",
    );
    assert_eq!(line.as_deref(), Some("我自己写的"));
    let _ = std::fs::remove_dir_all(&root);
    drop(rx);
}

#[test]
fn a_palette_mod_recolors_the_cat_and_a_bad_one_is_skipped() {
    let root = mods_dir("look");
    write_mod(&root, "shadow", GOOD_LOOK.0, GOOD_LOOK.1);
    let (app, _rx) = instance_from(&root);
    let base = Look::from_breed(app.world.breed());
    let grey = base
        .with_overrides(&json!({"fur": "#5b5f7a", "eye": "#f4d35e"}))
        .unwrap();
    assert_eq!(app.look, grey);
    // 配色之外的东西照常：内置台词在，工具也登记了。
    assert_eq!(app.mods.active_count(), 2);
    assert!(app.tool_exists("shadow__ping"));
    // 写错的配色不用，回退到当前品种默认外观，mod 本身照常在。
    write_mod(&root, "shadow", BAD_LOOK.0, BAD_LOOK.1);
    let (mut app, _rx) = instance_from(&root);
    assert_eq!(app.look, base);
    assert!(app.tool_exists("shadow__ping"));
    // 改好了重载就换上，删掉重载就回到当前品种默认外观。
    write_mod(&root, "shadow", GOOD_LOOK.0, GOOD_LOOK.1);
    handle(&mut app, Control::ModReload);
    assert_eq!(app.look, grey);
    std::fs::remove_dir_all(root.join("shadow")).unwrap();
    handle(&mut app, Control::ModReload);
    assert_eq!(app.look, base);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn reloading_drops_lines_the_old_mods_had_queued() {
    let root = mods_dir("queue");
    write_mod(
        &root,
        "chatter",
        "permissions = [\"speak\"]\n",
        r#"
        voocat.on("signal", function() voocat.say("旧 mod 排的话") end)
        "#,
    );
    let (mut app, _rx) = instance_from(&root);
    // 猫正说着一句长话，旧 mod 的话排上队。
    app.world.say("主人正在说话", app.clock.mono(), 600_000);
    app.mod_signal(&whisker_core::perceive::Signal::Booted);
    assert_eq!(app.mods.queued().len(), 1);
    // mod 换过了，排着的话不该再冒出来。
    handle(&mut app, Control::ModReload);
    assert!(app.mods.queued().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_brain_is_told_the_line_the_hook_chose() {
    // 配了大模型：它得知的规则版的话就是钩子挑的那句；钩子也没给时不出现空引号。
    let (mut app, _rx) = with_bundled();
    let (seen_tx, seen_rx) = mpsc::channel::<Vec<whisker_llm::Message>>();
    app.brain = Some(crate::runtime::brain::Brain::fake(
        Memory::default(),
        move |job| {
            let _ = seen_tx.send(job.messages.clone());
            Err(whisker_llm::client::LlmError::Stream("测试不开网络".into()))
        },
    ));
    app.execute(Effect::Speak {
        reason: Reason::Morning,
        text: String::new(),
        ms: 5000,
    })
    .unwrap();
    let messages = seen_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let said = app
        .world
        .speech(app.clock.mono())
        .unwrap_or_default()
        .to_string();
    assert!(messages[1].content.contains(&said), "{messages:?} {said}");
    let (mut app, _rx) = instance(Mods::empty());
    let (seen_tx, seen_rx) = mpsc::channel::<Vec<whisker_llm::Message>>();
    app.brain = Some(crate::runtime::brain::Brain::fake(
        Memory::default(),
        move |job| {
            let _ = seen_tx.send(job.messages.clone());
            Err(whisker_llm::client::LlmError::Stream("测试不开网络".into()))
        },
    ));
    app.execute(Effect::Speak {
        reason: Reason::Morning,
        text: String::new(),
        ms: 5000,
    })
    .unwrap();
    let messages = seen_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!messages[1].content.contains("规则版"), "{messages:?}");
}

#[test]
fn circadian_local_hour_injection_and_phase_lines() {
    use whisker_core::{behavior::DayPhase, mind::FlavorReason};

    let (mut app, rx) = with_bundled();
    assert_eq!(app.world.local_hour(), None);
    assert_eq!(app.world.day_phase(), DayPhase::Neutral);

    // 凌晨 02:10：运行时在观测拍自动注入 Event::LocalHour，default-lines 切到深夜语气。
    pin_local(&mut app, 2 * 3600 + 600);
    let mut last_tick = None;
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.local_hour(), Some(2));
    assert_eq!(app.world.day_phase(), DayPhase::LateNight);

    let late_yawn = [
        "哈啊——都这么晚啦，眼皮快粘一块了……",
        "好困喵……主人还不睡吗？",
        "哈啊——夜深了，我也困得不行……",
    ];
    let late_returned = [
        "这么晚才回来呀，早点休息喵～",
        "夜深啦，回来就快歇会儿吧。",
        "大半夜回来辛苦啦，早点躺下哦。",
    ];
    let late_streak = [
        "这么晚还一直盯着屏幕，快歇一会儿吧喵。",
        "夜深了，伸个懒腰早点睡哦～",
        "很晚啦，明天再接着忙吧，眼睛会累的。",
    ];
    for _ in 0..20 {
        let y = app
            .mod_speech(&Reason::Flavor(FlavorReason::Yawn), "")
            .unwrap();
        assert!(late_yawn.contains(&y.as_str()), "late yawn: {y}");
        let r = app
            .mod_speech(
                &Reason::Returned {
                    minutes: 5,
                    back: Back::Short,
                },
                "",
            )
            .unwrap();
        assert!(late_returned.contains(&r.as_str()), "late returned: {r}");
        let s = app
            .mod_speech(&Reason::WorkStreak { minutes: 50 }, "")
            .unwrap();
        assert!(late_streak.contains(&s.as_str()), "late streak: {s}");
    }

    // 切到破晓 06:00：小时变化时再次注入 LocalHour，早安台词使用破晓语气。
    pin_local(&mut app, 6 * 3600);
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.local_hour(), Some(6));
    assert_eq!(app.world.day_phase(), DayPhase::Dawn);
    let dawn_morning = [
        "天刚亮呢……早安，再眯一会儿吗？",
        "起得好早呀，我还迷糊着呢～",
        "清晨的空气好安静呀，早安喵。",
    ];
    for _ in 0..10 {
        let m = app.mod_speech(&Reason::Morning, "").unwrap();
        assert!(dawn_morning.contains(&m.as_str()), "dawn morning: {m}");
    }

    // 切到上午 09:00：短离归来使用清爽上午语气。
    pin_local(&mut app, 9 * 3600);
    app.step(&rx, &mut last_tick).unwrap();
    assert_eq!(app.world.local_hour(), Some(9));
    assert_eq!(app.world.day_phase(), DayPhase::Morning);
    let morning_returned = [
        "早安回来啦！今天精神满满喵～",
        "上午好呀，刚去忙什么啦？",
        "上午回来啦，顺手伸个懒腰吧～",
    ];
    for _ in 0..10 {
        let r = app
            .mod_speech(
                &Reason::Returned {
                    minutes: 5,
                    back: Back::Short,
                },
                "",
            )
            .unwrap();
        assert!(
            morning_returned.contains(&r.as_str()),
            "morning returned: {r}"
        );
    }
}
