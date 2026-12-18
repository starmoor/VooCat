//! bench 命令的 24 小时确定性虚拟长跑压测与状态不变量校验。

use std::time::Instant;

use whisker_core::{
    apps::Category,
    effect::Effect,
    event::{Event, PeerCat},
    geom::{Point, Rect},
    mind::{Reminder, ReminderSchedule},
    perceive::Lifecycle,
    stats::Action,
    time::{MonoMs, UnixMs},
    world::World,
};

use super::SoakReport;

/// 单步允许产生的最大信号数，超过视为队列泄漏。
const MAX_SIGNALS_PER_STEP: usize = 32;
/// 模拟压测单步虚拟时长：1 秒（24 小时 = 86,400 步）。
const STEP_MS: u64 = 1_000;
/// 基准起点墙钟：2026-12-15 08:00:00 +08:00。
const BASE_UNIX_MS: u64 = 1_797_292_800_000;
const OFFSET_SECS: i32 = 8 * 3600;

/// 确定性推进 `hours` 小时虚拟时间，每步校验不变量（窗口边界、数值、姿态、信号队列上界）。
pub fn run_soak(hours: u64) -> SoakReport {
    let started = Instant::now();
    let steps = hours.saturating_mul(3_600);
    let work = Rect::new(0, 0, 1920, 1040);
    let size = Point::new(192, 288);
    let init_pos = Point::new(1700, 720);
    let mut world = World::new(init_pos, size, work, 0x566F_6F43_6174_0009);

    world.handle(Event::InputAvailable(true));
    world.handle(Event::Reminders(vec![Reminder::with_schedule(
        "r-water".into(),
        "喝口水".into(),
        ReminderSchedule::Interval {
            every_ms: 45 * 60_000,
            from_secs: 9 * 3600,
            to_secs: 18 * 3600,
        },
    )]));

    let apps: &[(&str, &str, Category)] = &[
        ("VS Code", "VooCat - Visual Studio Code", Category::Work),
        ("Edge", "Rust Docs - Edge", Category::Browser),
        ("WeChat", "WeChat", Category::Comms),
        ("Windows Terminal", "Windows Terminal", Category::Work),
    ];

    let mut signals_total = 0u64;
    let mut max_signals_per_step = 0usize;
    let mut usage_spans = 0u64;
    let mut speech_events = 0u64;
    let mut move_events = 0u64;
    let mut failure: Option<String> = None;

    for step in 0..steps {
        let offset_ms = step.saturating_mul(STEP_MS);
        let mono = MonoMs(offset_ms);
        let unix = UnixMs(BASE_UNIX_MS.saturating_add(offset_ms));
        let hour_of_day = ((step / 3_600) + 8) % 24;
        let is_away = (12..13).contains(&hour_of_day) || !(7..23).contains(&hour_of_day);
        let idle_ms = if is_away {
            900_000
        } else {
            (step % 15) * 1_000
        };

        // 模拟锁屏、解锁、睡眠与唤醒补算。
        if step > 0 && step % 3_600 == 0 {
            if hour_of_day == 12 || hour_of_day == 23 {
                let _ = world.handle(Event::Lifecycle {
                    what: Lifecycle::Lock,
                    now: unix,
                });
                let _ = world.handle(Event::InputAvailable(false));
            } else if hour_of_day == 13 || hour_of_day == 8 {
                let _ = world.handle(Event::Lifecycle {
                    what: Lifecycle::Unlock,
                    now: unix,
                });
                let _ = world.handle(Event::InputAvailable(true));
            } else if hour_of_day == 3 {
                let _ = world.handle(Event::Lifecycle {
                    what: Lifecycle::Suspend,
                    now: unix,
                });
            } else if hour_of_day == 6 {
                let _ = world.handle(Event::Lifecycle {
                    what: Lifecycle::Resume,
                    now: unix,
                });
                let _ = world.handle(Event::CatchUp {
                    elapsed_ms: 3 * 3_600_000,
                });
            }
        }

        // 每 10 分钟切换一次前台应用。
        if !is_away && step % 600 == 0 {
            let (exe, title, category) = apps[((step / 600) as usize) % apps.len()];
            let _ = world.handle(Event::Focus {
                exe: exe.into(),
                title: title.into(),
                category,
                pid: 1000 + ((step / 600) % 4) as u32,
                rect: Some(Rect::new(120, 80, 1280, 800)),
                now: unix,
            });
        }

        // 每 30 秒移动光标与敲键。
        if !is_away && step % 30 == 0 {
            let cx = 200 + ((step * 37) % 1500) as i32;
            let cy = 150 + ((step * 23) % 750) as i32;
            let _ = world.handle(Event::Cursor {
                pos: Point::new(cx, cy),
                on_body: false,
            });
            let _ = world.handle(Event::Key);
        }

        // 每 2 小时模拟一次短暂密码框聚焦与失焦。
        if step % 7_200 == 120 {
            let _ = world.handle(Event::PasswordFocus {
                focused: true,
                now: mono,
            });
        } else if step % 7_200 == 130 {
            let _ = world.handle(Event::PasswordFocus {
                focused: false,
                now: mono,
            });
        }

        // 每 3 小时模拟同伴猫出现与离开。
        if step % 10_800 == 300 {
            let _ = world.handle(Event::Peers(vec![PeerCat {
                id: "cat-2".into(),
                pos: Point::new(1400, 720),
                head: Point::new(1520, 880),
                facing_left: false,
                sleeping: false,
            }]));
        } else if step % 10_800 == 600 {
            let _ = world.handle(Event::Peers(Vec::new()));
        }

        // 每 4 小时喂一次食和水，防止长期极端数值。
        if step > 0 && step % 14_400 == 0 {
            let _ = world.handle(Event::Action(Action::Eat));
            let _ = world.handle(Event::Action(Action::Drink));
        }

        let obs_effects = world.handle(Event::Observe {
            now: unix,
            mono,
            idle_ms,
            offset_secs: OFFSET_SECS,
        });
        let tick_effects = world.handle(Event::Tick { now: mono });

        for eff in obs_effects.into_iter().chain(tick_effects) {
            match eff {
                Effect::RecordUsage(_) => usage_spans += 1,
                Effect::Speak { .. } => speech_events += 1,
                Effect::MoveWindow { pos } => {
                    move_events += 1;
                    if !pos_in_work(pos, work, size) {
                        failure = Some(format!("step {step}: MoveWindow out of bounds {pos:?}"));
                        break;
                    }
                }
                _ => {}
            }
        }
        if failure.is_some() {
            break;
        }

        let signals = world.take_signals();
        max_signals_per_step = max_signals_per_step.max(signals.len());
        signals_total += signals.len() as u64;
        if signals.len() > MAX_SIGNALS_PER_STEP {
            failure = Some(format!(
                "step {step}: signal queue burst {} > {MAX_SIGNALS_PER_STEP}",
                signals.len()
            ));
            break;
        }

        if let Some(err) = check_invariants(&world, mono, work, size) {
            failure = Some(format!("step {step}: {err}"));
            break;
        }
    }

    SoakReport {
        hours,
        steps,
        signals_total,
        max_signals_per_step,
        usage_spans,
        speech_events,
        move_events,
        elapsed_ms: started.elapsed().as_millis() as u64,
        passed: failure.is_none(),
        failure,
    }
}

fn pos_in_work(pos: Point, work: Rect, size: Point) -> bool {
    pos.x >= work.x
        && pos.y >= work.y
        && pos.x <= work.right() - size.x
        && pos.y <= work.bottom() - size.y
}

fn check_invariants(world: &World, now: MonoMs, work: Rect, size: Point) -> Option<String> {
    if world.is_done() {
        return Some("world unexpectedly quit".into());
    }
    if !pos_in_work(world.pos, work, size) {
        return Some(format!("window out of bounds: {:?}", world.pos));
    }
    let needs = world.needs();
    for (name, val) in [
        ("hunger", needs.hunger),
        ("thirst", needs.thirst),
        ("fatigue", needs.fatigue),
        ("weight", needs.weight),
        ("happiness", needs.happiness),
        ("health", needs.health),
        ("muscle", needs.muscle),
    ] {
        if !val.is_finite() || !(0.0..=100.0).contains(&val) {
            return Some(format!("invalid need {name}={val}"));
        }
    }
    let bw = needs.body_weight_kg();
    if !bw.is_finite() || !(2.0..=10.0).contains(&bw) {
        return Some(format!("invalid body_weight_kg={bw}"));
    }
    let pose = world.pose(now);
    let scalars: [f32; 18] = [
        pose.body_dx,
        pose.body_dy,
        pose.body_squash,
        pose.eye_open,
        pose.gaze_x,
        pose.gaze_y,
        pose.cover_eyes,
        pose.cover_peek,
        pose.leg_dx[0],
        pose.leg_dx[1],
        pose.leg_dx[2],
        pose.leg_dx[3],
        pose.leg_lift[0],
        pose.leg_lift[1],
        pose.leg_lift[2],
        pose.leg_lift[3],
        pose.paw_lift[0],
        pose.paw_lift[1],
    ];
    if scalars.iter().any(|v| !v.is_finite()) {
        return Some("non-finite pose scalar".into());
    }
    None
}
