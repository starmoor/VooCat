//! 动作风味台词的守卫门控短路与副作用意图丢弃回归测试。

use whisker_core::{
    behavior::Behavior,
    event::Event,
    gaze::CoverPhase,
    geom::Point,
    mind::FlavorReason,
    onboard::OnboardAct,
    time::{Clock, MonoMs},
};
use whisker_mod::ModHost;

use super::super::builtin::{clear_bubble, instance_from, mods_dir, write_mod};
use super::{exec_flavor, put_to_sleep, spy_hits, spy_instance};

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
