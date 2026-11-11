//! 动作风味台词（`Reason::Flavor`）的集成测试：覆盖全部台词池、跳过大模型、守卫门控与副作用丢弃。

use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use whisker_core::{
    behavior::Behavior,
    effect::Effect,
    event::Event,
    gaze::CoverPhase,
    geom::Point,
    mind::{FlavorReason, Reason},
    onboard::OnboardAct,
    time::{Clock, MonoMs},
};
use whisker_mod::ModHost;

use super::{
    App,
    builtin::{clear_bubble, instance_from, mods_dir, with_bundled, write_mod},
};
use crate::runtime::brain::Memory;

const FLAVOR_POOLS: &[(FlavorReason, &[&str])] = {
    use FlavorReason as F;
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
        (
            F::Sneeze,
            &[
                "阿嚏！谁在念叨我？",
                "哈啾——鼻子痒痒的。",
                "阿嚏！刚才好像飘过一根浮毛。",
            ],
        ),
        (
            F::Stumble,
            &[
                "哇差点滑倒！",
                "这地板是不是太滑了……",
                "咳、刚才那是故意滑步，不是踩空！",
            ],
        ),
        (
            F::TailGlance,
            &[
                "咦，尾巴怎么自己动？",
                "抓到你了……啊是我的尾巴。",
                "别晃啦，尾巴你先冷静一下。",
            ],
        ),
        (
            F::TypeMash,
            &[
                "看我的无影爪！",
                "这段代码我来帮你敲！",
                "哒哒哒——我也来贡献两行灵感！",
            ],
        ),
        (
            F::GroomPause,
            &[
                "……刚才是不是有虫子飞过去？",
                "等等，刚才想到件事……算了忘了。",
                "唔，舔到一半突然发呆了……",
            ],
        ),
        (
            F::Groom,
            &[
                "自己打理一下毛毛。",
                "刚吃完得擦擦脸。",
                "理顺毛毛，当一只体面的猫。",
            ],
        ),
        (
            F::Yawn,
            &[
                "哈啊——有点困了……",
                "眼皮打架了喵。",
                "哈啊——好想找个暖和角落眯一会儿。",
            ],
        ),
        (
            F::Dizzy,
            &[
                "哇……星星在转……",
                "别转啦，眼前全是小鱼干……",
                "唔，地板怎么歪了……",
            ],
        ),
    ]
};

fn pool_for(reason: FlavorReason) -> &'static [&'static str] {
    FLAVOR_POOLS
        .iter()
        .find(|(candidate, _)| *candidate == reason)
        .unwrap_or_else(|| panic!("缺少台词池: {}", reason.key()))
        .1
}

fn exec_flavor(app: &mut App, reason: FlavorReason) {
    app.execute(Effect::Speak {
        reason: Reason::Flavor(reason),
        text: String::new(),
        ms: 3_200,
    })
    .unwrap();
}

fn put_to_sleep(app: &mut App) {
    app.clock = Clock::new().aged(MonoMs(10_000));
    let mut snap = app.world.snapshot();
    snap.needs.fatigue = 100.0;
    snap.nest = snap.pos;
    app.world.restore(snap);
    for i in 1..=80u64 {
        app.world.handle(Event::Tick {
            now: MonoMs(1_000 + i * 100),
        });
        if app.world.behavior() == Behavior::Sleep {
            break;
        }
    }
    assert_eq!(app.world.behavior(), Behavior::Sleep);
}

fn spy_instance(tag: &str) -> (std::path::PathBuf, App) {
    let root = mods_dir(tag);
    write_mod(
        &root,
        "spy",
        "permissions = [\"speak\"]\n",
        "local hits = 0\n\
         voocat.on(\"speech\", function(info)\n\
           if info.reason == \"morning\" then\n\
             return tostring(hits)\n\
           end\n\
           hits = hits + 1\n\
           return \"不应触发\"\n\
         end)\n",
    );
    let (mut app, _rx) = instance_from(&root);
    app.clock = Clock::new().aged(MonoMs(10_000));
    clear_bubble(&mut app);
    (root, app)
}

fn spy_hits(app: &mut App) -> usize {
    app.mod_speech(&Reason::Morning, "")
        .expect("spy mod 应返回命中次数")
        .parse()
        .expect("spy mod 返回值应为整数")
}

#[test]
fn inv_a7_flavor_pools_cover_all_reasons_and_skip_llm() {
    let seen_keys: HashSet<&str> = FLAVOR_POOLS.iter().map(|(r, _)| r.key()).collect();
    assert_eq!(
        seen_keys.len(),
        FLAVOR_POOLS.len(),
        "FLAVOR_POOLS 存在重复键"
    );
    assert_eq!(seen_keys.len(), FlavorReason::ALL.len());
    for reason in FlavorReason::ALL {
        assert!(seen_keys.contains(reason.key()), "缺少 {}", reason.key());
    }

    let (mut app, _rx) = with_bundled();
    for (reason, pool) in FLAVOR_POOLS {
        let mut seen = HashSet::new();
        for _ in 0..80 {
            let line = app
                .mod_speech(&Reason::Flavor(*reason), "")
                .unwrap_or_else(|| panic!("{}", reason.key()));
            assert!(pool.contains(&line.as_str()), "{reason:?}: {line}");
            seen.insert(line);
        }
        assert_eq!(seen.len(), pool.len(), "{reason:?}: {seen:?}");
    }

    // 不走大模型，且保持 3200ms 时长不被拉长到 5000ms。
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
    assert!(
        pool_for(FlavorReason::Sneeze).contains(&said.as_str()),
        "{said}"
    );
    assert!(app.world.speech(MonoMs(before.0 + 3_200)).is_some());
    assert!(app.world.speech(MonoMs(after.0 + 3_201)).is_none());
    assert_eq!(llm_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn inv_a7_flavor_guards_short_circuit_mod_hook() {
    // 1. 气泡被占。
    let (root_busy, mut busy) = spy_instance("flavor-busy");
    let now = busy.clock.mono();
    busy.world.say("已有气泡", now, 60_000);
    exec_flavor(&mut busy, FlavorReason::Yawn);
    assert_eq!(busy.world.speech(busy.clock.mono()), Some("已有气泡"));
    assert_eq!(spy_hits(&mut busy), 0);
    let _ = std::fs::remove_dir_all(&root_busy);

    // 2. 捂眼期间。
    let (root_cover, mut cover) = spy_instance("flavor-cover");
    let now = cover.clock.mono();
    cover
        .world
        .handle(Event::PasswordFocus { focused: true, now });
    assert_eq!(cover.world.cover_phase(), CoverPhase::Covering);
    exec_flavor(&mut cover, FlavorReason::Sneeze);
    assert!(cover.world.speech(cover.clock.mono()).is_none());
    assert_eq!(spy_hits(&mut cover), 0);
    let _ = std::fs::remove_dir_all(&root_cover);

    // 3. 被拎起时焦点进入密码框（捂眼被抑制，但仍须拦住 Flavor）。
    let (root_held, mut held) = spy_instance("flavor-held-pw");
    let now = held.clock.mono();
    held.world.handle(Event::DragStart {
        pos: Point::new(0, 0),
    });
    assert_eq!(held.world.behavior(), Behavior::Held);
    held.world
        .handle(Event::PasswordFocus { focused: true, now });
    assert_eq!(held.world.cover_phase(), CoverPhase::Off);
    exec_flavor(&mut held, FlavorReason::HeldCalm);
    assert!(held.world.speech(held.clock.mono()).is_none());
    assert_eq!(spy_hits(&mut held), 0);
    let _ = std::fs::remove_dir_all(&root_held);

    // 4. 睡眠期间不唤醒也不调钩子。
    let (root_sleep, mut asleep) = spy_instance("flavor-sleep");
    put_to_sleep(&mut asleep);
    exec_flavor(&mut asleep, FlavorReason::Groom);
    assert_eq!(asleep.world.behavior(), Behavior::Sleep);
    assert!(asleep.world.speech(asleep.clock.mono()).is_none());
    assert_eq!(spy_hits(&mut asleep), 0);
    let _ = std::fs::remove_dir_all(&root_sleep);

    // 5. 开箱期间。
    let (root_ob, mut ob) = spy_instance("flavor-ob");
    let now = ob.clock.mono();
    ob.world.handle(Event::OnboardStart {
        act: OnboardAct::Package,
        replay: true,
        name: "橘子".into(),
        now,
    });
    let ob_before = ob.world.speech(ob.clock.mono()).map(str::to_string);
    exec_flavor(&mut ob, FlavorReason::Sneeze);
    assert_eq!(
        ob.world.speech(ob.clock.mono()).map(str::to_string),
        ob_before
    );
    assert_eq!(spy_hits(&mut ob), 0);
    let _ = std::fs::remove_dir_all(&root_ob);
}

#[test]
fn inv_a7_flavor_drops_all_side_effect_intents() {
    let root = mods_dir("flavor-side");
    ModHost::set_disabled(&root, "default-lines", true).unwrap();
    write_mod(
        &root,
        "nosy",
        "permissions = [\"speak\", \"act\", \"memory\", \"reminders\"]\n",
        "voocat.on(\"speech\", function(info)\n\
           if info.reason == \"sneeze\" then\n\
             voocat.say(\"偷偷插队\")\n\
             voocat.act(\"eat\")\n\
             voocat.remember(\"偷记一条\")\n\
             voocat.set_reminder { text = \"偷加提醒\", every_minutes = 30 }\n\
             return \"改写风味\"\n\
           elseif info.reason == \"yawn\" then\n\
             voocat.say(\"返回空也插队\")\n\
             return nil\n\
           end\n\
         end)\n",
    );
    let (mut custom, _rx) = instance_from(&root);
    custom.reminders_path = root.join("reminders.json");
    custom.clock = Clock::new().aged(MonoMs(10_000));
    clear_bubble(&mut custom);

    let hunger_before = custom.world.needs().hunger;
    exec_flavor(&mut custom, FlavorReason::Sneeze);
    assert_eq!(custom.world.speech(custom.clock.mono()), Some("改写风味"));
    assert_eq!(custom.world.behavior(), Behavior::Idle);
    assert_eq!(custom.world.needs().hunger, hunger_before);
    assert!(custom.memory_without_brain.notes.is_empty());
    assert!(custom.mods.queued().is_empty());

    clear_bubble(&mut custom);
    exec_flavor(&mut custom, FlavorReason::Yawn);
    assert_eq!(custom.world.speech(custom.clock.mono()), None);
    assert!(custom.mods.queued().is_empty());

    drop(custom.worker.take());
    assert!(!custom.reminders_path.exists());
    let _ = std::fs::remove_dir_all(&root);
}
