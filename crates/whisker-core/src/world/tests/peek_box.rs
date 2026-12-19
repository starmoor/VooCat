//! 「钻纸箱躲猫猫」三段演出循环、鼠标探爪冷却、点击/超时蹦出、自主触发、6 类安全门控、逗猫互斥与 `RigPose` 道具编码单测。

use crate::{
    apps::Category,
    behavior::Behavior,
    effect::Effect,
    event::{Event, PeekBoxCommand},
    geom::{Point, Rect, floor_y},
    mind::Reason,
    onboard::OnboardAct,
    perceive::WindowInfo,
    sound::SoundCue,
    stage_prop::{PeekBoxStage, PropKind, PropPhase, decode_peek_box_param},
    stats::Action,
    time::MonoMs,
    world::{
        PEEK_BOX_AUTO_IDLE_MIN_MS, PEEK_BOX_HIDE_MAX_MS, PEEK_BOX_POP_MS,
        PEEK_BOX_SWAT_COOLDOWN_MS, PEEK_BOX_SWAT_MS, World,
    },
};

fn base_world() -> (World, Rect, Point) {
    let work = Rect::new(0, 0, 1920, 1040);
    let size = Point::new(192, 288);
    let fy = floor_y(&work, &Rect::new(0, 0, size.x, size.y));
    let mut world = World::new(Point::new(600, fy), size, work, 2026);
    let _ = world.handle(Event::InputAvailable(true));
    (world, work, size)
}

fn step_ticks(world: &mut World, now: &mut u64, count: usize, dt: u64) -> Vec<Effect> {
    let mut fx = Vec::new();
    for _ in 0..count {
        *now += dt;
        fx.extend(world.handle(Event::Tick { now: MonoMs(*now) }));
    }
    fx
}

#[test]
fn peek_box_full_cycle_hide_swat_cooldown_click_pop_and_rig_prop_encoding() {
    let (mut world, _work, size) = base_world();
    let mut now = 1_000u64;
    let _ = world.handle(Event::Tick { now: MonoMs(now) });

    // 1. Start 进入 Hide，并等待 250ms 道具入场过渡完成进入 Active(Hide)
    let start_fx = world.handle(Event::PeekBox(PeekBoxCommand::Start));
    assert!(world.peek_box_active());
    assert_eq!(world.peek_box_status().stage, Some(PeekBoxStage::Hide));
    assert!(start_fx.iter().any(|e| matches!(
        e,
        Effect::PlaySound {
            cue: SoundCue::BoxRustle,
            ..
        }
    )));

    step_ticks(&mut world, &mut now, 20, 16);
    let rig_hide = world.rig_pose(MonoMs(now));
    let sp_hide = rig_hide.stage_prop.expect("Hide 阶段应写入 PeekBox 道具");
    assert_eq!(sp_hide.kind, PropKind::PeekBox);
    match sp_hide.phase {
        PropPhase::Active(param) => {
            let (stage, progress) = decode_peek_box_param(param);
            assert_eq!(stage, PeekBoxStage::Hide);
            assert!((0.0..=1.0).contains(&progress));
        }
        other => panic!("Hide 阶段完成入场后应处于 Active，实际={other:?}"),
    }

    // 2. 鼠标靠近箱口触发 Swat（伴随音效与俏皮台词），并验证 RigPose 编码为 Swat
    let center = Point::new(world.pos.x + size.x / 2, world.pos.y + size.y / 2);
    let _ = world.handle(Event::Cursor {
        pos: center,
        on_body: true,
    });
    let swat_fx = step_ticks(&mut world, &mut now, 1, 16);
    assert_eq!(world.peek_box_status().stage, Some(PeekBoxStage::Swat));
    assert_eq!(world.peek_box_status().swat_count, 1);
    assert!(swat_fx.iter().any(|e| matches!(
        e,
        Effect::PlaySound {
            cue: SoundCue::Chirp,
            ..
        }
    )));
    assert!(swat_fx.iter().any(|e| matches!(
        e,
        Effect::Speak {
            reason: Reason::Petted {
                action: Action::Play
            },
            ..
        }
    )));

    step_ticks(&mut world, &mut now, 10, 16);
    let sp_swat = world
        .rig_pose(MonoMs(now))
        .stage_prop
        .expect("Swat 阶段应持续输出 PeekBox 道具");
    assert_eq!(sp_swat.kind, PropKind::PeekBox);
    if let PropPhase::Active(param) = sp_swat.phase {
        assert_eq!(decode_peek_box_param(param).0, PeekBoxStage::Swat);
    } else {
        panic!("Swat 阶段应处于 Active");
    }

    // 3. Swat 结束后回到 Hide，且冷却期间即使鼠标仍在箱口也不会鬼畜连拍
    step_ticks(
        &mut world,
        &mut now,
        (PEEK_BOX_SWAT_MS / 16) as usize + 2,
        16,
    );
    assert_eq!(world.peek_box_status().stage, Some(PeekBoxStage::Hide));
    assert_eq!(world.peek_box_status().swat_count, 1);
    step_ticks(&mut world, &mut now, 10, 16);
    assert_eq!(
        world.peek_box_status().swat_count,
        1,
        "冷却未结束前不应连续触发探爪"
    );

    // 冷却结束后再次触发第二次探爪
    step_ticks(
        &mut world,
        &mut now,
        (PEEK_BOX_SWAT_COOLDOWN_MS / 16) as usize + 5,
        16,
    );
    assert!(world.peek_box_status().swat_count >= 2);

    // 4. 左键点击（Event::Poke）立即触发 Pop 惊喜蹦出并给予喜悦与台词反馈
    let joy_before = world.affect().joy;
    let pop_fx = world.handle(Event::Poke {
        annoyed: false,
        now: MonoMs(now),
    });
    assert_eq!(world.peek_box_status().stage, Some(PeekBoxStage::Pop));
    assert!(world.affect().joy > joy_before);
    assert!(pop_fx.iter().any(|e| matches!(
        e,
        Effect::Speak {
            reason: Reason::Petted {
                action: Action::Play
            },
            ..
        }
    )));

    step_ticks(&mut world, &mut now, 10, 16);
    let sp_pop = world
        .rig_pose(MonoMs(now))
        .stage_prop
        .expect("Pop 阶段应输出 PeekBox 道具");
    if let PropPhase::Active(param) = sp_pop.phase {
        assert_eq!(decode_peek_box_param(param).0, PeekBoxStage::Pop);
    } else {
        panic!("Pop 阶段应处于 Active");
    }

    // 5. Pop 结束后退出躲猫猫，道具平滑退场回归日常行为
    step_ticks(
        &mut world,
        &mut now,
        (PEEK_BOX_POP_MS / 16) as usize + 4,
        16,
    );
    assert!(!world.peek_box_active());
    assert_eq!(world.peek_box_status().stage, None);
    // 再推进 250ms 完成 220ms 道具退场
    step_ticks(&mut world, &mut now, 20, 16);
    assert!(world.rig_pose(MonoMs(now)).stage_prop.is_none());
}

#[test]
fn peek_box_hide_timeout_triggers_pop_and_returns_to_idle() {
    let (mut world, _work, _size) = base_world();
    let mut now = 1_000u64;
    let _ = world.handle(Event::Tick { now: MonoMs(now) });
    let _ = world.handle(Event::PeekBox(PeekBoxCommand::Start));
    assert_eq!(world.peek_box_status().stage, Some(PeekBoxStage::Hide));

    let mut saw_pop = false;
    let max_steps = ((PEEK_BOX_HIDE_MAX_MS + PEEK_BOX_POP_MS) / 100) as usize + 20;
    for _ in 0..max_steps {
        step_ticks(&mut world, &mut now, 1, 100);
        if world.peek_box_status().stage == Some(PeekBoxStage::Pop) {
            saw_pop = true;
        }
        if !world.peek_box_active() {
            break;
        }
    }
    assert!(saw_pop, "躲藏超时后应自动切入 Pop 惊喜蹦出");
    assert!(!world.peek_box_active(), "Pop 结束后应回归日常状态");
}

#[test]
fn peek_box_autonomous_trigger_respects_dnd_and_triggers_on_ground_idle() {
    // 1. 免打扰开启时绝不自主钻纸箱
    {
        let (mut world, _work, _size) = base_world();
        let mut now = 1_000u64;
        let _ = world.set_do_not_disturb(true);
        let _ = world.handle(Event::Tick { now: MonoMs(now) });
        step_ticks(
            &mut world,
            &mut now,
            (PEEK_BOX_AUTO_IDLE_MIN_MS / 200) as usize + 10,
            200,
        );
        assert!(!world.peek_box_active(), "免打扰期间不得自主钻纸箱");
    }

    // 2. 地面闲置达到阈值后低频自主进入躲猫猫
    {
        let (mut world, _work, _size) = base_world();
        let mut now = 1_000u64;
        let _ = world.handle(Event::Tick { now: MonoMs(now) });
        let mut triggered = false;
        for _ in 0..((PEEK_BOX_AUTO_IDLE_MIN_MS / 200) as usize + 30) {
            // 保持猫处于地面 Idle，验证自主触发路径
            world.behavior.current = Behavior::Idle;
            step_ticks(&mut world, &mut now, 1, 200);
            if world.peek_box_active() {
                triggered = true;
                break;
            }
        }
        assert!(triggered, "地面闲置满阈值后应允许低频自主钻纸箱");
        assert_eq!(world.peek_box_status().stage, Some(PeekBoxStage::Hide));
    }
}

#[test]
fn peek_box_safety_gates_and_laser_mutual_exclusion() {
    // 1. 全屏应用安全退出
    {
        let (mut world, work, _) = base_world();
        let _ = world.handle(Event::PeekBox(PeekBoxCommand::Start));
        assert!(world.peek_box_active());
        let _ = world.handle(Event::Windows(vec![WindowInfo {
            id: 1,
            pid: 1,
            rect: work,
            title: "Game".into(),
            app: "game.exe".into(),
            category: Category::Game,
            minimized: false,
            fullscreen: true,
        }]));
        assert!(!world.peek_box_active(), "全屏应用时应立刻安全退出");
        let _ = world.handle(Event::PeekBox(PeekBoxCommand::Start));
        assert!(!world.peek_box_active(), "全屏期间应拒绝启动");
    }

    // 2. 密码框聚焦安全退出
    {
        let (mut world, _, _) = base_world();
        let _ = world.handle(Event::PeekBox(PeekBoxCommand::Start));
        assert!(world.peek_box_active());
        let _ = world.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(1_200),
        });
        assert!(!world.peek_box_active(), "密码框聚焦时应立刻安全退出");
    }

    // 3. 开箱流程安全退出
    {
        let (mut world, _, _) = base_world();
        let _ = world.handle(Event::PeekBox(PeekBoxCommand::Start));
        assert!(world.peek_box_active());
        let _ = world.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: true,
            name: "小橘".into(),
            now: MonoMs(1_300),
        });
        assert!(!world.peek_box_active(), "进入开箱时应立刻安全退出");
    }

    // 4. 离场安全退出
    {
        let (mut world, _, _) = base_world();
        let _ = world.handle(Event::PeekBox(PeekBoxCommand::Start));
        assert!(world.peek_box_active());
        let _ = world.handle(Event::RequestQuit {
            reason: "test".into(),
            now: MonoMs(1_400),
        });
        assert!(!world.peek_box_active(), "进入离场时应立刻安全退出");
    }

    // 5. 被拖起（Held）安全退出
    {
        let (mut world, _, _) = base_world();
        let _ = world.handle(Event::PeekBox(PeekBoxCommand::Start));
        assert!(world.peek_box_active());
        let _ = world.handle(Event::DragStart {
            pos: Point::new(660, 820),
        });
        assert_eq!(world.behavior(), Behavior::Held);
        assert!(!world.peek_box_active(), "被拖起时应立刻安全退出");
    }

    // 6. 免打扰安全退出
    {
        let (mut world, _, _) = base_world();
        let _ = world.handle(Event::PeekBox(PeekBoxCommand::Start));
        assert!(world.peek_box_active());
        let _ = world.set_do_not_disturb(true);
        assert!(!world.peek_box_active(), "开启免打扰时应立刻安全退出");
    }

    // 7. 与激光逗猫模式双向互斥
    {
        let (mut world, _, _) = base_world();
        let _ = world.handle(Event::PeekBox(PeekBoxCommand::Start));
        assert!(world.peek_box_active());
        let _ = world.handle(Event::LaserMode(true));
        assert!(world.laser_active());
        assert!(!world.peek_box_active(), "开启激光逗猫时应自动退出躲猫猫");
        let _ = world.handle(Event::PeekBox(PeekBoxCommand::Start));
        assert!(!world.peek_box_active(), "激光逗猫激活期间应拒绝钻纸箱");
    }
}
