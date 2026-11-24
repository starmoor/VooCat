//! 照顾互动多变体解析与 `World` 端安全边界单元测试。

use std::collections::BTreeSet;

use crate::{
    affect::Affect,
    behavior::{Behavior, CareReaction, care_behavior, care_reaction},
    event::Event,
    geom::{Point, Rect},
    onboard::OnboardAct,
    stats::{Action, Personality},
    time::MonoMs,
    world::{MENU_ACTIONS, World},
};

const ALL_ACTIONS: [Action; 6] = [
    Action::Pet,
    Action::Eat,
    Action::Drink,
    Action::Play,
    Action::Snack,
    Action::Stretch,
];

fn make_world() -> World {
    let work = Rect::new(0, 0, 1920, 1040);
    let mut w = World::new(Point::new(900, 752), Point::new(192, 288), work, 42);
    w.handle(Event::Tick { now: MonoMs(1_000) });
    w
}

#[test]
fn care_behavior_preserves_r9b_compatibility() {
    assert_eq!(care_behavior(Action::Stretch), Some(Behavior::Stretch));
    for action in [
        Action::Pet,
        Action::Eat,
        Action::Drink,
        Action::Play,
        Action::Snack,
    ] {
        assert_eq!(care_behavior(action), None);
    }
}

#[test]
fn all_six_actions_hit_at_least_two_distinct_variants_deterministically() {
    let affect = Affect {
        joy: 0.25,
        fear: 0.0,
        anger: 0.0,
    };
    let personality = Personality::default();

    for action in ALL_ACTIONS {
        // 同一输入（含 MonoMs(0)）重复调用结果必须完全一致。
        let at_zero = care_reaction(action, MonoMs(0), affect, personality);
        assert_eq!(
            at_zero,
            care_reaction(action, MonoMs(0), affect, personality)
        );

        let mut seen_variants = BTreeSet::new();
        let mut seen_signatures = Vec::new();
        for step in 0..64u64 {
            let r = care_reaction(action, MonoMs(step * 1_373), affect, personality);
            if let Some(b) = r.behavior {
                assert!(
                    b.spec().external_allowed,
                    "{action:?} 返回了非外部白名单行为 {b:?}"
                );
            }
            if let Some(f) = r.follow_up {
                assert!(
                    f.spec().external_allowed,
                    "{action:?} 返回了非外部白名单衔接行为 {f:?}"
                );
            }
            if let Some(m) = r.micro {
                let host = r.behavior.unwrap_or(Behavior::Idle);
                assert!(
                    m.spec().hosts.contains(host),
                    "{action:?} 的微动作 {m:?} 与宿主 {host:?} 不兼容"
                );
            }
            seen_variants.insert(r.variant);
            if !seen_signatures.contains(&r) {
                seen_signatures.push(r);
            }
        }
        assert!(
            seen_variants.len() >= 2 && seen_signatures.len() >= 2,
            "{action:?} 必须至少命中 2 种不同变体，实际 {seen_signatures:?}"
        );
    }
}

fn find_time_for_reaction(
    action: Action,
    affect: Affect,
    personality: Personality,
    pred: impl Fn(CareReaction) -> bool,
) -> (MonoMs, CareReaction) {
    for step in 1..256u64 {
        let now = MonoMs(step * 1_000);
        let r = care_reaction(action, now, affect, personality);
        if pred(r) {
            return (now, r);
        }
    }
    panic!("未找到满足条件的变体时间点：{action:?}");
}

#[test]
fn world_action_and_menu_trigger_expected_behavior_or_micro() {
    // 1. Event::Action(Action::Play) 命中 Pounce 或 Watch 变体
    let mut w = make_world();
    let (t_play, r_play) = find_time_for_reaction(Action::Play, w.affect(), w.personality(), |r| {
        r.behavior == Some(Behavior::Pounce)
    });
    w.handle(Event::Tick { now: t_play });
    w.handle(Event::Action(Action::Play));
    assert_eq!(w.behavior(), r_play.behavior.unwrap());

    // 2. Event::Menu(Action::Pet) 命中带行为的变体（先按 react 叠加 joy 后的情绪查时刻）
    let mut w2 = make_world();
    let mut expected_affect = w2.affect();
    expected_affect.apply_impulse(crate::affect::AffectChannel::Joy, 0.18);
    let (t_pet, r_pet) =
        find_time_for_reaction(Action::Pet, expected_affect, w2.personality(), |r| {
            r.behavior.is_some()
        });
    let pet_idx = MENU_ACTIONS
        .iter()
        .position(|a| *a == Action::Pet)
        .expect("菜单应包含 Pet");
    w2.handle(Event::Menu {
        item: pet_idx,
        now: t_pet,
    });
    assert_eq!(w2.behavior(), r_pet.behavior.unwrap());

    // 3. Event::Action(Action::Drink) 命中纯微动作变体时不破坏 Idle 并激活微动作
    let mut w3 = make_world();
    let (t_drink, r_drink) =
        find_time_for_reaction(Action::Drink, w3.affect(), w3.personality(), |r| {
            r.behavior.is_none() && r.micro.is_some()
        });
    w3.handle(Event::Tick { now: t_drink });
    w3.handle(Event::Action(Action::Drink));
    assert_eq!(w3.behavior(), Behavior::Idle);
    assert_eq!(w3.active_micro_ids().0, r_drink.micro);
}

#[test]
fn world_guards_suppress_care_reaction_during_onboard_password_and_held() {
    // 1. 开箱流程中不误触发
    let mut w_ob = make_world();
    w_ob.handle(Event::OnboardStart {
        act: OnboardAct::Package,
        replay: true,
        name: "团子".into(),
        now: MonoMs(2_000),
    });
    w_ob.handle(Event::Action(Action::Play));
    assert_eq!(w_ob.behavior(), Behavior::Idle);
    assert_eq!(w_ob.active_micro_ids(), (None, None));

    // 2. 密码框聚焦捂眼期间不误触发
    let mut w_pwd = make_world();
    w_pwd.handle(Event::PasswordFocus {
        focused: true,
        now: MonoMs(2_000),
    });
    w_pwd.handle(Event::Action(Action::Play));
    w_pwd.handle(Event::Menu {
        item: 0,
        now: MonoMs(3_000),
    });
    assert_eq!(w_pwd.behavior(), Behavior::Idle);
    assert_eq!(w_pwd.active_micro_ids(), (None, None));

    // 3. 被拎起拖拽（Held）期间不打断物理态、不注入非 Held 微动作
    let mut w_held = make_world();
    w_held.handle(Event::DragStart {
        pos: Point::new(960, 820),
    });
    assert_eq!(w_held.behavior(), Behavior::Held);
    w_held.handle(Event::Action(Action::Play));
    w_held.handle(Event::Menu {
        item: 0,
        now: MonoMs(4_000),
    });
    assert_eq!(w_held.behavior(), Behavior::Held);
    assert_eq!(w_held.active_micro_ids(), (None, None));
}
