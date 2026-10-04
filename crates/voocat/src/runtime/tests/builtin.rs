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

fn write_mod(root: &std::path::Path, id: &str, manifest: &str, init: &str) {
    let dir = root.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("mod.toml"),
        format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\n{manifest}"),
    )
    .unwrap();
    std::fs::write(dir.join("init.lua"), init).unwrap();
}

fn mods_dir(tag: &str) -> std::path::PathBuf {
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

fn with_bundled() -> (App, Receiver<ControlRequest>) {
    let clock = Clock::new();
    let mods = Mods::bundled_only(&clock);
    let (mut app, rx) = instance(mods);
    app.clock = clock;
    (app, rx)
}

/// 按 `root` 里现在的 mod 起一个实例，时钟与 mod 登记时用的是同一个。
fn instance_from(root: &std::path::Path) -> (App, Receiver<ControlRequest>) {
    let clock = Clock::new();
    let (mods, reports) = Mods::load(root.to_path_buf(), &clock);
    assert!(reports.iter().all(|report| report.ok), "{reports:?}");
    let (mut app, rx) = instance(mods);
    app.clock = clock;
    (app, rx)
}

/// 上一句的气泡还挂着几秒，量下一句之前先收掉。
fn clear_bubble(app: &mut App) {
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
    let reasons: Vec<(Reason, Vec<&str>)> = vec![
        (
            Reason::Returned {
                minutes: 60,
                back: Back::Lunch,
            },
            LUNCH_LINES.to_vec(),
        ),
        (
            Reason::Returned {
                minutes: 60,
                back: Back::Dinner,
            },
            vec!["晚上好呀，是去吃晚饭了吗？", "回来啦，晚饭吃了什么？"],
        ),
        (
            Reason::Returned {
                minutes: 300,
                back: Back::Long,
            },
            vec!["可算回来了，我都睡了好几觉。", "好久不见！你出去了好久呢。"],
        ),
        (
            Reason::Returned {
                minutes: 5,
                back: Back::Short,
            },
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
            vec!["电脑醒啦，我也跟着醒了。", "刚跟着电脑睡了一觉，精神多了。"],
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
            vec!["我肚子饿了，给我点吃的吧。", "喵……好饿，右键点我可以喂我。"],
        ),
        (Reason::Thirsty, vec!["我渴了，给我添点水吧。"]),
        (
            Reason::Petted {
                action: Action::Pet,
            },
            PET_LINES.to_vec(),
        ),
        (
            Reason::Petted {
                action: Action::Eat,
            },
            vec!["好吃！", "谢谢主人，我吃饱啦。", "喵呜，还想再吃一点。"],
        ),
        (
            Reason::Petted {
                action: Action::Drink,
            },
            vec!["咕嘟咕嘟……", "解渴！"],
        ),
        (
            Reason::Petted {
                action: Action::Play,
            },
            vec!["再来一次！", "好好玩，下次还玩。"],
        ),
        (
            Reason::Petted {
                action: Action::Snack,
            },
            vec!["还有吗？", "零食最好吃了。"],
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
    // 摸头之外的未知动作有句兜底的。
    assert_eq!(
        app.mod_speech(
            &Reason::Petted {
                action: Action::Stretch
            },
            ""
        )
        .as_deref(),
        Some("喵～")
    );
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

const FLAVOR_POOLS: &[(whisker_core::mind::FlavorReason, &[&str])] = {
    use whisker_core::mind::FlavorReason as F;
    &[
        (
            F::HeldCalm,
            &[
                "唔……命运的后颈皮。",
                "带我去哪呀？",
                "失重了喵……",
                "轻点拎，我重着呢。",
            ],
        ),
        (
            F::HeldStruggle,
            &[
                "放开我！我自己会走！",
                "别拎脖子呀，挠你哦！",
                "哈——不许动手动脚！",
                "放我下来，要炸毛了！",
            ],
        ),
        (
            F::Dropped,
            &[
                "安全着陆。",
                "吓死猫了，脚终于沾地了。",
                "哼，下次不许这么拎。",
            ],
        ),
        (F::Sneeze, &["阿嚏！谁在念叨我？", "哈啾——鼻子痒痒的。"]),
        (F::Stumble, &["哇差点滑倒！", "这地板是不是太滑了……"]),
        (
            F::TailGlance,
            &["咦，尾巴怎么自己动？", "抓到你了……啊是我的尾巴。"],
        ),
        (F::TypeMash, &["看我的无影爪！", "这段代码我来帮你敲！"]),
        (
            F::GroomPause,
            &[
                "……刚才是不是有虫子飞过去？",
                "等等，刚才想到件事……算了忘了。",
            ],
        ),
        (F::Groom, &["自己打理一下毛毛。", "刚吃完得擦擦脸。"]),
        (F::Yawn, &["哈啊——有点困了……", "眼皮打架了喵。"]),
    ]
};

fn exec_flavor(app: &mut App, reason: whisker_core::mind::FlavorReason) {
    app.execute(Effect::Speak {
        reason: Reason::Flavor(reason),
        text: String::new(),
        ms: 3_200,
    })
    .unwrap();
}

#[test]
fn inv_a7_flavor_lines_cover_pools_skip_llm_drop_intents_and_respect_guards() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use whisker_core::{
        behavior::Behavior, gaze::CoverPhase, mind::FlavorReason, onboard::OnboardAct, time::Clock,
    };

    // 1. 全部 10 组 Flavor 台词池都能命中且不越界。
    let (mut app, _rx) = with_bundled();
    assert_eq!(FLAVOR_POOLS.len(), FlavorReason::ALL.len());
    for (reason, pool) in FLAVOR_POOLS {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..80 {
            let line = app
                .mod_speech(&Reason::Flavor(*reason), "")
                .unwrap_or_else(|| panic!("{}", reason.key()));
            assert!(pool.contains(&line.as_str()), "{reason:?}: {line}");
            seen.insert(line);
        }
        assert_eq!(seen.len(), pool.len(), "{reason:?}: {seen:?}");
    }

    // 2. 不走大模型，且保持 3200ms 时长不被拉长到 5000ms。
    app.clock = Clock::new().aged(MonoMs(10_000));
    clear_bubble(&mut app);
    let llm_calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = Arc::clone(&llm_calls);
    app.brain = Some(crate::runtime::brain::Brain::fake(
        Memory::default(),
        move |_| {
            calls_ref.fetch_add(1, Ordering::SeqCst);
            panic!("Flavor 台词不应请求大模型");
        },
    ));
    let before = app.clock.mono();
    exec_flavor(&mut app, FlavorReason::Sneeze);
    let after = app.clock.mono();
    let said = app.world.speech(after).expect("应显示喷嚏台词").to_string();
    assert!(FLAVOR_POOLS[3].1.contains(&said.as_str()), "{said}");
    assert!(app.world.speech(MonoMs(before.0 + 3_200)).is_some());
    assert!(app.world.speech(MonoMs(after.0 + 3_201)).is_none());
    assert_eq!(llm_calls.load(Ordering::SeqCst), 0);

    // 3. 气泡被占、捂眼、睡眠、开箱时均不覆盖或不唤醒。
    let now = app.clock.mono();
    app.world.say("已有气泡", now, 60_000);
    exec_flavor(&mut app, FlavorReason::Yawn);
    assert_eq!(app.world.speech(app.clock.mono()), Some("已有气泡"));

    clear_bubble(&mut app);
    let now = app.clock.mono();
    app.world
        .handle(Event::PasswordFocus { focused: true, now });
    assert_eq!(app.world.cover_phase(), CoverPhase::Covering);
    exec_flavor(&mut app, FlavorReason::Sneeze);
    assert!(app.world.speech(app.clock.mono()).is_none());

    let (mut asleep, _rx) = with_bundled();
    asleep.clock = Clock::new().aged(MonoMs(10_000));
    let mut snap = asleep.world.snapshot();
    snap.needs.fatigue = 100.0;
    snap.nest = snap.pos;
    asleep.world.restore(snap);
    for i in 1..=80u64 {
        asleep.world.handle(Event::Tick {
            now: MonoMs(1_000 + i * 100),
        });
        if asleep.world.behavior() == Behavior::Sleep {
            break;
        }
    }
    assert_eq!(asleep.world.behavior(), Behavior::Sleep);
    exec_flavor(&mut asleep, FlavorReason::Groom);
    assert_eq!(asleep.world.behavior(), Behavior::Sleep);
    assert!(asleep.world.speech(asleep.clock.mono()).is_none());

    let (mut ob, _rx) = with_bundled();
    ob.clock = Clock::new().aged(MonoMs(10_000));
    ob.world.handle(Event::OnboardStart {
        act: OnboardAct::Package,
        replay: true,
        name: "橘子".into(),
        now: ob.clock.mono(),
    });
    let ob_before = ob.world.speech(ob.clock.mono()).map(str::to_string);
    exec_flavor(&mut ob, FlavorReason::Sneeze);
    assert_eq!(
        ob.world.speech(ob.clock.mono()).map(str::to_string),
        ob_before
    );

    // 4. Flavor 钩子里发出的 voocat.say / voocat.act 副作用被丢弃。
    let root = mods_dir("flavor-side");
    write_mod(
        &root,
        "nosy",
        "permissions = [\"speak\", \"act\"]\n",
        "voocat.on(\"speech\", function(info)\n\
         if info.reason == \"sneeze\" then\n\
           voocat.say(\"偷偷插队\")\n\
           voocat.act(\"pounce\")\n\
           return \"改写风味\"\n\
         end\n\
         end)\n",
    );
    let (mut custom, _rx) = instance_from(&root);
    custom.clock = Clock::new().aged(MonoMs(10_000));
    clear_bubble(&mut custom);
    exec_flavor(&mut custom, FlavorReason::Sneeze);
    assert_eq!(custom.world.speech(custom.clock.mono()), Some("改写风味"));
    assert_eq!(custom.world.behavior(), Behavior::Idle);
    assert!(custom.mods.queued().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}
