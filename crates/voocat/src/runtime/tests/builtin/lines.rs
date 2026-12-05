//! 默认台词内置 mod 的原因覆盖、无台词静默与菜单摸头即时说话测试。

use serde_json::json;
use whisker_core::{
    effect::Effect,
    event::Event,
    mind::{Back, Reason},
    stats::Action,
    time::MonoMs,
    world::MENU_ACTIONS,
};

use super::{
    LUNCH_LINES, PET_LINES, WATER_LINES, back_at_lunch, clear_bubble, instance,
    reach_water_reminder, tick_after, with_bundled,
};
use crate::runtime::{
    control::{Control, handle},
    mods::Mods,
};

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
