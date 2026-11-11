//! 默认台词这部分的测试：内置 mod 接上后猫按原因说话，停掉它猫就只剩动作，用户能用自己的版本盖掉它。
//! 配色包也在这里：mod 交的配色换到猫身上，写错了不用但 mod 照常用。

use serde_json::json;
use whisker_core::{
    effect::Effect,
    event::Event,
    mind::{Back, Reason},
    perceive::Lifecycle,
    stats::Action,
    time::{MonoMs, UnixMs},
    world::MENU_ACTIONS,
};
use whisker_mod::ModHost;
use whisker_render::cat::Look;

use super::*;
use crate::runtime::{
    brain::Memory,
    control::{Control, handle},
    mods::Mods,
};

pub(super) fn write_mod(root: &std::path::Path, id: &str, manifest: &str, init: &str) {
    let dir = root.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("mod.toml"),
        format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\n{manifest}"),
    )
    .unwrap();
    std::fs::write(dir.join("init.lua"), init).unwrap();
}

pub(super) fn mods_dir(tag: &str) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "voocat-builtin-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

/// 把实例的本地时刻钉在 `secs`。headless 平台的时区是 UTC，偏移按此刻的 UTC 时刻反推。
fn pin_local(app: &mut App, secs: u32) {
    let (_, now) = local_parts(app.clock.unix(), 0);
    let offset = ((i64::from(secs) - i64::from(now.0)).rem_euclid(86_400)) as i32;
    app.clock_override = Some((offset, MonoMs(u64::MAX)));
}

fn instance(mods: Mods) -> (App, Receiver<ControlRequest>) {
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    app.mods = mods;
    app.sync_mod_context();
    app.apply_mod_look();
    (app, rx)
}

pub(super) fn with_bundled() -> (App, Receiver<ControlRequest>) {
    let clock = Clock::new();
    let mods = Mods::bundled_only(&clock);
    let (mut app, rx) = instance(mods);
    app.clock = clock;
    (app, rx)
}

/// 按 `root` 里现在的 mod 起一个实例，时钟与 mod 登记时用的是同一个。
pub(super) fn instance_from(root: &std::path::Path) -> (App, Receiver<ControlRequest>) {
    let clock = Clock::new();
    let (mods, reports) = Mods::load(root.to_path_buf(), &clock);
    assert!(reports.iter().all(|report| report.ok), "{reports:?}");
    let (mut app, rx) = instance(mods);
    app.clock = clock;
    (app, rx)
}

/// 上一句的气泡还挂着几秒，量下一句之前先收掉。
pub(super) fn clear_bubble(app: &mut App) {
    app.world.say("", MonoMs(0), 0);
}

/// 12:30 解锁，90 分钟前锁的屏。信号要等下一拍心思看过才轮得到说话。
fn back_at_lunch(app: &mut App, rx: &Receiver<ControlRequest>) {
    pin_local(app, 12 * 3600 + 1800);
    let now = app.clock.unix();
    app.feed(vec![Event::Lifecycle {
        what: Lifecycle::Lock,
        now: UnixMs(now.0 - 90 * 60_000),
    }])
    .unwrap();
    app.feed(vec![Event::Lifecycle {
        what: Lifecycle::Unlock,
        now,
    }])
    .unwrap();
    let mut last_tick = None;
    app.step(rx, &mut last_tick).unwrap();
}

/// 实例起来之后第 `elapsed_ms` 毫秒的一拍，主人一直在。墙钟与单调时钟一起往前拨。
fn tick_after(app: &mut App, elapsed_ms: u64) -> Vec<Effect> {
    let mono = MonoMs(elapsed_ms);
    let now = UnixMs(app.clock.unix().0 + elapsed_ms);
    let effects = app.world.handle(Event::Observe {
        now,
        mono,
        idle_ms: 0,
        offset_secs: app.local_offset(mono),
    });
    for effect in &effects {
        app.execute(effect.clone()).unwrap();
    }
    effects
}

/// 走到喝水提醒到点：先一拍让心思起算，再走到一个间隔之后。
fn reach_water_reminder(app: &mut App) {
    tick_after(app, 60_000);
    tick_after(app, 60_000 + 56 * 60_000);
}

const LUNCH_LINES: &[&str] = &[
    "刚刚是吃饭去了吗？中午吃了什么呀？",
    "回来啦！午饭吃了什么好吃的？",
    "午饭吃饱了吗？我闻着有点香呢。",
];
const WATER_LINES: &[&str] = &[
    "主人，喝口水吧～",
    "该喝水啦，我去把碗也添上。",
    "喝口水，顺便让眼睛休息一下。",
];
const PET_LINES: &[&str] = &["呼噜呼噜～", "再摸一会儿嘛。", "最喜欢主人了。"];

#[test]
fn with_the_bundled_lines_the_cat_asks_about_lunch() {
    let (mut app, rx) = with_bundled();
    back_at_lunch(&mut app, &rx);
    let said = app
        .world
        .speech(app.clock.mono())
        .unwrap_or_default()
        .to_string();
    assert!(LUNCH_LINES.contains(&said.as_str()), "{said}");
    // 内置 mod 在清单里标着内置。
    let listed = handle(&mut app, Control::ModList);
    assert_eq!(listed["mods"][0]["id"], "default-lines");
    assert_eq!(listed["mods"][0]["bundled"], true);
    assert_eq!(listed["bundled"], json!(["default-lines"]));
}

#[test]
fn without_the_bundled_lines_the_cat_only_acts() {
    // 一个 mod 都没有的实例：内核照常决定想说话、顺手做动作，但没人给话，猫不出声。
    let (mut app, rx) = instance(Mods::empty());
    back_at_lunch(&mut app, &rx);
    assert_eq!(app.world.speech(app.clock.mono()), None);
    // 喝水提醒到点：猫自己去喝一口，口渴降了，嘴上不说。
    let thirst = app.world.needs().thirst;
    let effects = tick_after(&mut app, 60_000);
    assert!(
        effects
            .iter()
            .all(|effect| !matches!(effect, Effect::Speak { .. }))
    );
    let effects = tick_after(&mut app, 60_000 + 56 * 60_000);
    assert!(
        matches!(
            effects
                .iter()
                .find(|effect| matches!(effect, Effect::Speak { .. })),
            Some(Effect::Speak {
                reason: Reason::Water,
                ..
            })
        ),
        "{effects:?}"
    );
    assert!(
        app.world.needs().thirst < thirst,
        "提醒喝水时猫自己该喝一口"
    );
    assert_eq!(
        app.world.speech(MonoMs(60_000 + 56 * 60_000)),
        None,
        "没有台词的 mod，猫不该说话"
    );
    // 同一条路有内置台词时，那一句就说出来了。
    let (mut app, _rx) = with_bundled();
    clear_bubble(&mut app);
    reach_water_reminder(&mut app);
    // 气泡的截止时刻按真实的单调时钟算，不按喂给内核的那个。
    let said = app
        .world
        .speech(app.clock.mono())
        .unwrap_or_default()
        .to_string();
    assert!(WATER_LINES.contains(&said.as_str()), "{said}");
}

#[test]
fn every_reason_but_manual_reminders_gets_a_line() {
    // 内核的每一类原因都要有话接着，不能有哪一类是哑的。手动提醒的文字是主人写的，钩子不插嘴。
    let (mut app, _rx) = with_bundled();
    let ret = |minutes, back| Reason::Returned { minutes, back };
    let pet = |action| Reason::Petted { action };
    let reasons: Vec<(Reason, Vec<&str>)> = vec![
        (ret(60, Back::Lunch), LUNCH_LINES.to_vec()),
        (
            ret(60, Back::Dinner),
            vec![
                "晚上好呀，是去吃晚饭了吗？",
                "回来啦，晚饭吃了什么？",
                "吃过晚饭回来啦，晚上陪我待会儿吧。",
            ],
        ),
        (
            ret(300, Back::Long),
            vec![
                "可算回来了，我都睡了好几觉。",
                "好久不见！你出去了好久呢。",
                "你终于回来啦，我都在窗边等半天了。",
            ],
        ),
        (
            ret(5, Back::Short),
            vec!["你回来啦～", "咦，刚才去哪了？", "我守着电脑呢，你去哪了？"],
        ),
        (
            Reason::WorkStreak { minutes: 50 },
            vec![
                "起来走走吧，我陪你伸个懒腰。",
                "坐太久啦，去活动活动～",
                "该站起来走走喽，肩颈也要放松。",
            ],
        ),
        (
            Reason::Resumed { minutes: 60 },
            vec![
                "电脑醒啦，我也跟着醒了。",
                "刚跟着电脑睡了一觉，精神多了。",
                "唔……屏幕亮了，伸个懒腰继续营业。",
            ],
        ),
        (Reason::Water, WATER_LINES.to_vec()),
        (
            Reason::Morning,
            vec![
                "早上好！起床喝水了吗？",
                "早安～昨晚睡得好吗？",
                "早上好，先喝杯水吧。",
            ],
        ),
        (
            Reason::Hungry,
            vec![
                "我肚子饿了，给我点吃的吧。",
                "喵……好饿，右键点我可以喂我。",
                "碗空啦，小肚子在咕噜咕噜叫呢。",
            ],
        ),
        (
            Reason::Thirsty,
            vec![
                "我渴了，给我添点水吧。",
                "喵……嗓子有点干，想喝口水。",
                "水碗见底啦，帮我倒点新鲜水吧。",
            ],
        ),
        (pet(Action::Pet), PET_LINES.to_vec()),
        (
            pet(Action::Eat),
            vec!["好吃！", "谢谢主人，我吃饱啦。", "喵呜，还想再吃一点。"],
        ),
        (
            pet(Action::Drink),
            vec!["咕嘟咕嘟……", "解渴！", "凉凉的，好舒服喵～"],
        ),
        (
            pet(Action::Play),
            vec!["再来一次！", "好好玩，下次还玩。", "抓到啦！这回合算我赢～"],
        ),
        (
            pet(Action::Snack),
            vec!["还有吗？", "零食最好吃了。", "咔嚓咔嚓，再来一小块嘛～"],
        ),
    ];
    for (reason, pool) in &reasons {
        let mut seen = std::collections::HashSet::new();
        // 随机挑话，多调几回把整池都见一遍，顺带确认没有哪一回掉到池子外面。
        for _ in 0..60 {
            let line = app
                .mod_speech(reason, "")
                .unwrap_or_else(|| panic!("{} 没有话", reason.key()));
            assert!(pool.contains(&line.as_str()), "{}：{line}", reason.key());
            seen.insert(line);
        }
        assert_eq!(
            seen.len(),
            pool.len(),
            "{}：{} 句话没都用到，只见到 {seen:?}",
            reason.key(),
            pool.len()
        );
    }
    // 摸头之外的未知动作走 reactions.misc 兜底池。
    let misc = ["喵～", "嗯？叫我呀？", "我在呢喵～"];
    let fallback = app
        .mod_speech(
            &Reason::Petted {
                action: Action::Stretch,
            },
            "",
        )
        .unwrap();
    assert!(misc.contains(&fallback.as_str()), "misc={fallback}");
    // 主人写的提醒原样保留。
    let reminder = Reason::Reminder { id: "r1".into() };
    assert_eq!(app.mod_speech(&reminder, "看看远处"), None);
}

#[test]
fn petting_from_a_menu_pick_makes_the_cat_speak_at_once() {
    let (mut app, _rx) = with_bundled();
    // 摸头走内核的菜单那一支，内核交出意图，运行时立刻问钩子，气泡从那一刻算起。
    let pet = MENU_ACTIONS
        .iter()
        .position(|action| *action == Action::Pet)
        .unwrap();
    for effect in app.world.handle(Event::Menu {
        item: pet,
        now: app.clock.mono(),
    }) {
        app.execute(effect).unwrap();
    }
    let said = app
        .world
        .speech(app.clock.mono())
        .unwrap_or_default()
        .to_string();
    assert!(PET_LINES.contains(&said.as_str()), "{said}");
}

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
fn a_palette_mod_recolors_the_cat_and_a_bad_one_is_skipped() {
    let root = mods_dir("look");
    write_mod(&root, "shadow", GOOD_LOOK.0, GOOD_LOOK.1);
    let (app, _rx) = instance_from(&root);
    let grey = Look::orange()
        .with_overrides(&json!({"fur": "#5b5f7a", "eye": "#f4d35e"}))
        .unwrap();
    assert_eq!(app.look, grey);
    // 配色之外的东西照常：内置台词在，工具也登记了。
    assert_eq!(app.mods.active_count(), 2);
    assert!(app.tool_exists("shadow__ping"));
    // 写错的配色不用，猫还是橘的，mod 本身照常在。
    write_mod(&root, "shadow", BAD_LOOK.0, BAD_LOOK.1);
    let (mut app, _rx) = instance_from(&root);
    assert_eq!(app.look, Look::orange());
    assert!(app.tool_exists("shadow__ping"));
    // 改好了重载就换上，删掉重载就回到默认。
    write_mod(&root, "shadow", GOOD_LOOK.0, GOOD_LOOK.1);
    handle(&mut app, Control::ModReload);
    assert_eq!(app.look, grey);
    std::fs::remove_dir_all(root.join("shadow")).unwrap();
    handle(&mut app, Control::ModReload);
    assert_eq!(app.look, Look::orange());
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
