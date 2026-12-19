//! 激光红点逗猫状态机、真实水平位移扑击、边界钳制、命中/扑空、体力收尾与安全退出门控单元测试。

use crate::{
    apps::Category,
    behavior::{Behavior, MicroId},
    effect::Effect,
    event::Event,
    geom::{Point, Rect, floor_y},
    mind::Reason,
    onboard::OnboardAct,
    perceive::{MouseKind, WindowInfo},
    stats::Action,
    terrain::win_to_foot,
    time::MonoMs,
    world::{LASER_DUST_MS, LASER_MAX_POUNCES, LASER_TRAIL_MAX, LaserPhase, World},
};

fn base_world(x: i32) -> (World, Rect, Point) {
    let work = Rect::new(0, 0, 1920, 1040);
    let size = Point::new(192, 288);
    let fy = floor_y(&work, &Rect::new(0, 0, size.x, size.y));
    let mut world = World::new(Point::new(x, fy), size, work, 42);
    let _ = world.handle(Event::InputAvailable(true));
    (world, work, size)
}

fn step_ticks(world: &mut World, now: &mut u64, count: usize, dt: u64) -> Vec<Effect> {
    let mut all = Vec::new();
    for _ in 0..count {
        *now += dt;
        all.extend(world.handle(Event::Tick { now: MonoMs(*now) }));
    }
    all
}

#[test]
fn laser_stalk_wiggle_pounce_produces_horizontal_displacement_and_hit_feedback() {
    let (mut world, _work, size) = base_world(500);
    let start_x = world.pos.x;
    let fy = world.pos.y;
    let mut now = 1_000u64;

    let _ = world.handle(Event::Tick { now: MonoMs(now) });
    let _ = world.handle(Event::LaserMode(true));
    assert!(world.laser_active());
    assert_eq!(world.laser_visual_state().phase, LaserPhase::Stalk);

    // 在猫右侧 130px 处连续移动光标形成短拖尾，随后停稳触发蓄力扭屁股与真实水平位移扑击。
    let target_x = start_x + size.x / 2 + 130;
    let target_y = fy + size.y - 40;
    for step in 0..6 {
        let pos = Point::new(target_x - 30 + step * 6, target_y);
        let _ = world.handle(Event::Cursor {
            pos,
            on_body: false,
        });
        let _ = world.handle(Event::Mouse {
            pos,
            kind: MouseKind::Move,
            now: MonoMs(now),
        });
        step_ticks(&mut world, &mut now, 1, 16);
    }

    let visual_stalk = world.laser_visual_state();
    assert!(visual_stalk.active);
    assert!(visual_stalk.dot.is_some());
    assert!(!visual_stalk.trail.is_empty());
    assert!(visual_stalk.trail.len() <= LASER_TRAIL_MAX);

    let mut saw_wiggle = false;
    let mut saw_pounce = false;
    let mut saw_mid_air_shift = false;
    let mut saw_hit_speak = false;
    let mut saw_dust = false;

    for _ in 0..140 {
        let fx = step_ticks(&mut world, &mut now, 1, 16);
        let vis = world.laser_visual_state();
        if vis.phase == LaserPhase::Wiggle {
            saw_wiggle = true;
        }
        if world.behavior() == Behavior::Pounce {
            saw_pounce = true;
            if world.pos.x > start_x + 20 && world.pos.y < fy {
                saw_mid_air_shift = true;
            }
        }
        if let Some(dust) = vis.landing_dust {
            saw_dust = true;
            assert!(dust.decay >= 0.0 && dust.decay <= 1.0);
        }
        if fx.iter().any(|e| {
            matches!(
                e,
                Effect::Speak {
                    reason: Reason::Petted {
                        action: Action::Play
                    },
                    ..
                }
            )
        }) {
            saw_hit_speak = true;
        }
        if vis.pounce_count >= 1 && vis.phase == LaserPhase::Cooldown {
            break;
        }
    }

    let vis = world.laser_visual_state();
    assert!(saw_wiggle, "应经过蓄力扭屁股阶段");
    assert!(saw_pounce, "应触发真实扑击");
    assert!(saw_mid_air_shift, "腾空阶段应产生向目标方向的真实水平位移");
    assert!(world.pos.x > start_x + 40, "落地后应产生明显正向水平位移");
    assert_eq!(vis.pounce_count, 1);
    assert_eq!(vis.hit_count, 1);
    assert_eq!(vis.miss_count, 0);
    assert_eq!(vis.last_pounce_hit, Some(true));
    assert!(saw_dust, "落地时应写入尘土特效参数");
    assert!(saw_hit_speak, "命中红点应触发轻快按爪台词信号");

    // 推进超过尘土衰减时长后，尘土特效自然消散。
    step_ticks(&mut world, &mut now, (LASER_DUST_MS / 16) as usize + 4, 16);
    assert!(world.laser_visual_state().landing_dust.is_none());
}

#[test]
fn laser_pounce_miss_triggers_head_tilt_and_records_dust() {
    let (mut world, _work, size) = base_world(500);
    let fy = world.pos.y;
    let mut now = 1_000u64;

    let _ = world.handle(Event::Tick { now: MonoMs(now) });
    let _ = world.handle(Event::LaserMode(true));

    let initial_dot = Point::new(world.pos.x + size.x / 2 + 120, fy + size.y - 40);
    let _ = world.handle(Event::Cursor {
        pos: initial_dot,
        on_body: false,
    });
    let _ = world.handle(Event::Mouse {
        pos: initial_dot,
        kind: MouseKind::Move,
        now: MonoMs(now),
    });

    // 推进到扑击刚起跳后，把光标瞬间拉远制造扑空。
    let mut moved_away = false;
    let mut saw_head_tilt = false;
    for _ in 0..160 {
        step_ticks(&mut world, &mut now, 1, 16);
        if world.behavior() == Behavior::Pounce && !moved_away {
            let far = Point::new(100, 120);
            let _ = world.handle(Event::Cursor {
                pos: far,
                on_body: false,
            });
            let _ = world.handle(Event::Mouse {
                pos: far,
                kind: MouseKind::Move,
                now: MonoMs(now),
            });
            moved_away = true;
        }
        if world.active_micro_ids().0 == Some(MicroId::HeadTilt) {
            saw_head_tilt = true;
        }
        let vis = world.laser_visual_state();
        if vis.miss_count >= 1 && world.behavior() == Behavior::Idle {
            break;
        }
    }

    let vis = world.laser_visual_state();
    assert!(moved_away, "应成功进入扑击阶段");
    assert_eq!(vis.miss_count, 1, "光标逃远后应判为扑空");
    assert_eq!(vis.hit_count, 0);
    assert_eq!(vis.last_pounce_hit, Some(false));
    assert!(
        vis.landing_dust.is_some_and(|d| !d.hit),
        "扑空落地也应写入尘土特效并标记未命中"
    );
    assert!(saw_head_tilt, "扑空后应延续歪头 HeadTilt 反馈");
}

#[test]
fn laser_pounce_clamps_strictly_to_window_platform_and_work_bounds() {
    let (mut world, work, size) = base_world(700);
    let win_rect = Rect::new(600, 520, 320, 300);
    let mut now = 1_000u64;
    let _ = world.handle(Event::Windows(vec![WindowInfo {
        id: 101,
        pid: 1,
        rect: win_rect,
        title: "Editor".into(),
        app: "code.exe".into(),
        category: Category::Other,
        minimized: false,
        fullscreen: false,
    }]));

    // 把猫稳稳放在窗顶靠右安全边附近，红点放在窗顶右侧悬空处。
    let plat = world
        .terrain()
        .platforms()
        .iter()
        .find(|p| p.id.window_id() == Some(101))
        .copied()
        .expect("窗顶平台应存在");
    let cat_win = Rect::new(0, 0, size.x, size.y);
    let start_pos =
        crate::terrain::foot_to_win(Point::new(plat.safe_r - 20, plat.y), &cat_win, 1.0);
    world.pos = start_pos;
    world.support = Some(plat.id);
    world.support_rect = Some(win_rect);

    let _ = world.handle(Event::Tick { now: MonoMs(now) });
    let _ = world.handle(Event::LaserMode(true));

    let off_edge_dot = Point::new(win_rect.right() + 260, plat.y - 20);
    let _ = world.handle(Event::Cursor {
        pos: off_edge_dot,
        on_body: false,
    });
    let _ = world.handle(Event::Mouse {
        pos: off_edge_dot,
        kind: MouseKind::Move,
        now: MonoMs(now),
    });

    for _ in 0..140 {
        step_ticks(&mut world, &mut now, 1, 16);
        assert!(
            world.pos.x >= work.x && world.pos.x + size.x <= work.right(),
            "扑击绝不可越出工作区左右边界：pos={:?}",
            world.pos
        );
        let foot = win_to_foot(world.pos, &world.rect(), 1.0);
        assert!(
            foot.x >= plat.safe_l && foot.x <= plat.safe_r,
            "窗顶扑击绝不可悬空掉出安全带：foot_x={} safe={}..={}",
            foot.x,
            plat.safe_l,
            plat.safe_r
        );
        if world.laser_visual_state().pounce_count >= 1 && world.behavior() != Behavior::Pounce {
            break;
        }
    }
    assert!(world.laser_visual_state().pounce_count >= 1);
}

#[test]
fn laser_stamina_threshold_exits_gracefully_into_knead_or_rest() {
    let (mut world, _work, size) = base_world(700);
    let fy = world.pos.y;
    let mut now = 1_000u64;
    let _ = world.handle(Event::Tick { now: MonoMs(now) });
    let _ = world.handle(Event::LaserMode(true));

    // 反复把红点放到猫身旁，直到累计扑击达体力阈值并优雅退出。
    let mut exited_gracefully = false;
    for _ in 0..900 {
        let dot = Point::new(world.pos.x + size.x / 2 + 60, fy + size.y - 40);
        let _ = world.handle(Event::Cursor {
            pos: dot,
            on_body: false,
        });
        let _ = world.handle(Event::Mouse {
            pos: dot,
            kind: MouseKind::Move,
            now: MonoMs(now),
        });
        step_ticks(&mut world, &mut now, 1, 16);
        if !world.laser_active() {
            exited_gracefully = true;
            break;
        }
    }

    assert!(exited_gracefully, "达到体力/扑击阈值后应优雅退出逗猫模式");
    let vis = world.laser_visual_state();
    assert!(!vis.active);
    assert_eq!(vis.phase, LaserPhase::Inactive);
    assert!(vis.dot.is_none());
    assert!(vis.trail.is_empty());
    assert!(vis.pounce_count >= LASER_MAX_POUNCES);
    assert!(
        matches!(
            world.behavior(),
            Behavior::Knead | Behavior::Yawn | Behavior::Idle
        ),
        "收尾后应自然进入踩奶或喘气休息，当前={:?}",
        world.behavior()
    );
}

#[test]
fn laser_safety_gates_auto_exit_cleanly() {
    // 1. 全屏应用安全退出
    {
        let (mut world, work, _) = base_world(500);
        let _ = world.handle(Event::LaserMode(true));
        assert!(world.laser_active());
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
        assert!(!world.laser_active(), "全屏应用时应自动安全退出");
        let _ = world.handle(Event::LaserMode(true));
        assert!(!world.laser_active(), "全屏期间应拒绝重新开启");
    }

    // 2. 密码框聚焦安全退出
    {
        let (mut world, _, _) = base_world(500);
        let _ = world.handle(Event::LaserMode(true));
        assert!(world.laser_active());
        let _ = world.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(1_200),
        });
        assert!(!world.laser_active(), "密码框聚焦时应自动安全退出");
    }

    // 3. 被拖起（Held）安全退出
    {
        let (mut world, _, _) = base_world(500);
        let _ = world.handle(Event::LaserMode(true));
        assert!(world.laser_active());
        let _ = world.handle(Event::DragStart {
            pos: Point::new(560, 820),
        });
        assert_eq!(world.behavior(), Behavior::Held);
        assert!(!world.laser_active(), "被拖起时应自动安全退出");
    }

    // 4. 开启免打扰（do_not_disturb）安全退出
    {
        let (mut world, _, _) = base_world(500);
        let _ = world.handle(Event::LaserMode(true));
        assert!(world.laser_active());
        let _ = world.set_do_not_disturb(true);
        assert!(!world.laser_active(), "开启免打扰时应自动安全退出");
        let _ = world.handle(Event::LaserMode(true));
        assert!(!world.laser_active(), "免打扰期间应拒绝重新开启");
    }

    // 5. 开箱安全退出
    {
        let (mut world, _, _) = base_world(500);
        let _ = world.handle(Event::LaserMode(true));
        assert!(world.laser_active());
        let _ = world.handle(Event::OnboardStart {
            act: OnboardAct::Package,
            replay: true,
            name: "小橘".into(),
            now: MonoMs(1_500),
        });
        assert!(!world.laser_active(), "进入开箱流程时应自动安全退出");
    }

    // 6. 离场安全退出
    {
        let (mut world, _, _) = base_world(500);
        let _ = world.handle(Event::LaserMode(true));
        assert!(world.laser_active());
        let _ = world.handle(Event::RequestQuit {
            reason: "test".into(),
            now: MonoMs(1_600),
        });
        assert!(!world.laser_active(), "进入离场演出时应自动安全退出");
    }
}
