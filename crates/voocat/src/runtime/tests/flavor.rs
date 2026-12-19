//! 动作风味台词（`Reason::Flavor`）的集成测试：台词池覆盖与跳过大模型。
//! 子模块导航：守卫门控短路与副作用意图丢弃回归 guards。

mod guards;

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
    mind::{FlavorReason, Reason},
    time::{Clock, MonoMs},
};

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

pub(super) fn exec_flavor(app: &mut App, reason: FlavorReason) {
    app.execute(Effect::Speak {
        reason: Reason::Flavor(reason),
        text: String::new(),
        ms: 3_200,
    })
    .unwrap();
}

pub(super) fn put_to_sleep(app: &mut App) {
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

pub(super) fn spy_instance(tag: &str) -> (std::path::PathBuf, App) {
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

pub(super) fn spy_hits(app: &mut App) -> usize {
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
