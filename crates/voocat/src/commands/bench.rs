//! bench：headless 性能剖析与 24 小时模拟稳定性压测。
//! 不建窗口、不连网络，验证长时间推进无 panic、队列有界、姿态与数值有限，并测单帧渲染耗时。

use std::{hint::black_box, io, time::Instant};

use serde_json::json;
use whisker_core::{
    apps::Category,
    effect::Effect,
    event::{Event, PeerCat},
    geom::{Point, Rect},
    mind::Reminder,
    perceive::Lifecycle,
    pose::{BodyMode, Pose},
    stats::Action,
    time::{MonoMs, UnixMs},
    world::World,
};
use whisker_render::{cat::Look, scene, text::Font};

use crate::{
    cli::{Opts, usage},
    commands::default_platform,
};

const DEFAULT_HOURS: u64 = 24;
const MAX_HOURS: u64 = 168;
const DEFAULT_FRAMES: usize = 120;
const MAX_FRAMES: usize = 2000;
const MIN_SCALE: f32 = 0.25;
const MAX_BENCH_SCALE: f32 = 4.0;
/// 渲染基准热身帧数，避免首帧字形/分配器冷启动扭曲 P95/Max。
const WARMUP_FRAMES: usize = 2;
/// 单步允许产生的最大信号数，超过视为队列泄漏。
const MAX_SIGNALS_PER_STEP: usize = 32;
/// 模拟压测单步虚拟时长：1 秒（24 小时 = 86,400 步）。
const STEP_MS: u64 = 1_000;
/// 基准起点墙钟：2026-12-15 08:00:00 +08:00。
const BASE_UNIX_MS: u64 = 1_797_292_800_000;
const OFFSET_SECS: i32 = 8 * 3600;

/// 虚拟长跑压测结果。
#[derive(Debug, Clone)]
pub struct SoakReport {
    pub hours: u64,
    pub steps: u64,
    pub signals_total: u64,
    pub max_signals_per_step: usize,
    pub usage_spans: u64,
    pub speech_events: u64,
    pub move_events: u64,
    pub elapsed_ms: u64,
    pub passed: bool,
    pub failure: Option<String>,
}

/// 渲染帧耗时基准结果。
#[derive(Debug, Clone)]
pub struct RenderReport {
    pub frames: usize,
    pub scale: f32,
    pub width: u32,
    pub height: u32,
    pub font_loaded: bool,
    pub avg_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
}

pub fn run(opts: &Opts, json_out: bool) -> io::Result<i32> {
    let hours = match opts.number::<u64>("hours").map_err(usage)? {
        Some(h) if (1..=MAX_HOURS).contains(&h) => h,
        Some(h) => {
            return Err(usage(format!("--hours 要在 1 到 {MAX_HOURS} 之间：{h}")));
        }
        None => DEFAULT_HOURS,
    };
    let frames = match opts.number::<usize>("frames").map_err(usage)? {
        Some(n) if (1..=MAX_FRAMES).contains(&n) => n,
        Some(n) => {
            return Err(usage(format!("--frames 要在 1 到 {MAX_FRAMES} 之间：{n}")));
        }
        None => DEFAULT_FRAMES,
    };
    let scale = match opts.scale().map_err(usage)? {
        Some(s) if s.is_finite() && (MIN_SCALE..=MAX_BENCH_SCALE).contains(&s) => s,
        Some(s) => {
            return Err(usage(format!(
                "bench 的 --scale 要在 {MIN_SCALE} 到 {MAX_BENCH_SCALE} 之间：{s}"
            )));
        }
        None => 1.0,
    };

    let platform = default_platform();
    let mem_before = platform.memory().ok();
    let soak = run_soak(hours);
    let mem_after_soak = platform.memory().ok();
    let render = run_render_bench(frames, scale)?;
    let mem_after_render = platform.memory().ok();

    let ok = soak.passed;
    if json_out {
        let out = json!({
            "ok": ok,
            "version": crate::cli::VERSION,
            "platform": platform.name(),
            "soak": {
                "hours": soak.hours,
                "steps": soak.steps,
                "signals_total": soak.signals_total,
                "max_signals_per_step": soak.max_signals_per_step,
                "usage_spans": soak.usage_spans,
                "speech_events": soak.speech_events,
                "move_events": soak.move_events,
                "elapsed_ms": soak.elapsed_ms,
                "passed": soak.passed,
                "failure": soak.failure,
            },
            "render": {
                "frames": render.frames,
                "scale": render.scale,
                "width": render.width,
                "height": render.height,
                "font_loaded": render.font_loaded,
                "avg_ms": round3(render.avg_ms),
                "p50_ms": round3(render.p50_ms),
                "p95_ms": round3(render.p95_ms),
                "max_ms": round3(render.max_ms),
            },
            "memory": {
                "working_set_before": mem_before.as_ref().map(|m| m.working_set_bytes),
                "working_set_after_soak": mem_after_soak.as_ref().map(|m| m.working_set_bytes),
                "working_set_after_render": mem_after_render.as_ref().map(|m| m.working_set_bytes),
                "private_before": mem_before.as_ref().map(|m| m.private_bytes),
                "private_after_soak": mem_after_soak.as_ref().map(|m| m.private_bytes),
                "private_after_render": mem_after_render.as_ref().map(|m| m.private_bytes),
            }
        });
        println!("{out}");
    } else {
        println!(
            "soak: {}h ({} steps) in {} ms — {}",
            soak.hours,
            soak.steps,
            soak.elapsed_ms,
            if soak.passed { "PASS" } else { "FAIL" }
        );
        if let Some(fail) = &soak.failure {
            println!("  failure: {fail}");
        }
        println!(
            "  signals={} (max/step={}) spans={} speech={} moves={}",
            soak.signals_total,
            soak.max_signals_per_step,
            soak.usage_spans,
            soak.speech_events,
            soak.move_events
        );
        println!(
            "render: {} frames ({}x{}, scale {:.2}, font={}) avg={:.3}ms p50={:.3}ms p95={:.3}ms max={:.3}ms",
            render.frames,
            render.width,
            render.height,
            render.scale,
            render.font_loaded,
            render.avg_ms,
            render.p50_ms,
            render.p95_ms,
            render.max_ms
        );
        if let (Some(b), Some(s), Some(r)) = (mem_before, mem_after_soak, mem_after_render) {
            println!(
                "memory: ws {} -> {} -> {} bytes, private {} -> {} -> {} bytes",
                b.working_set_bytes,
                s.working_set_bytes,
                r.working_set_bytes,
                b.private_bytes,
                s.private_bytes,
                r.private_bytes
            );
        }
    }

    Ok(if ok { 0 } else { 1 })
}

/// 确定性推进 `hours` 小时虚拟时间，每步校验不变量（窗口边界、数值、姿态、信号队列上界）。
pub fn run_soak(hours: u64) -> SoakReport {
    let started = Instant::now();
    let steps = hours.saturating_mul(3_600);
    let work = Rect::new(0, 0, 1920, 1040);
    let size = Point::new(192, 288);
    let init_pos = Point::new(1700, 720);
    let mut world = World::new(init_pos, size, work, 0x566F_6F43_6174_0009);

    world.handle(Event::InputAvailable(true));
    world.handle(Event::Reminders(vec![Reminder {
        id: "r-water".into(),
        text: "喝口水".into(),
        every_ms: 45 * 60_000,
        from_secs: 9 * 3600,
        to_secs: 18 * 3600,
    }]));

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

/// 基准渲染一组代表性姿态与气泡，先热身再统计单帧耗时分布。
pub fn run_render_bench(frames: usize, scale: f32) -> io::Result<RenderReport> {
    let look = Look::orange();
    let font = Font::load_system().ok();
    let cases: [(Pose, Option<&str>); 5] = [
        (Pose::default(), None),
        (
            Pose {
                mode: BodyMode::Stand,
                leg_dx: [6.0, -6.0, -5.0, 5.0],
                leg_lift: [3.0, 0.0, 0.0, 3.0],
                ..Pose::default()
            },
            None,
        ),
        (
            Pose {
                mode: BodyMode::Lie,
                eye_open: 0.0,
                ..Pose::default()
            },
            None,
        ),
        (
            Pose {
                mode: BodyMode::Sit,
                cover_eyes: 1.0,
                cover_peek: 0.0,
                eye_open: 0.0,
                ..Pose::default()
            },
            None,
        ),
        (
            Pose {
                mode: BodyMode::Sit,
                ..Pose::default()
            },
            Some("喝口水吧，已经连续工作一会儿了！"),
        ),
    ];

    for i in 0..WARMUP_FRAMES {
        let (pose, speech) = &cases[i % cases.len()];
        let speech = font.as_ref().and(*speech);
        let warmed = scene::render(pose, &look, speech, font.as_ref(), scale)
            .map_err(|e| io::Error::other(format!("bench 热身渲染失败：{e}")))?;
        black_box(&warmed.frame.rgba);
    }

    let mut samples_ms = Vec::with_capacity(frames);
    let mut width = 0;
    let mut height = 0;
    for i in 0..frames {
        let (pose, speech) = &cases[i % cases.len()];
        let speech = font.as_ref().and(*speech);
        let t0 = Instant::now();
        let rendered = scene::render(pose, &look, speech, font.as_ref(), scale)
            .map_err(|e| io::Error::other(format!("bench 渲染失败：{e}")))?;
        black_box(&rendered.frame.rgba);
        let ms = t0.elapsed().as_secs_f64() * 1_000.0;
        width = rendered.frame.width;
        height = rendered.frame.height;
        samples_ms.push(ms);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let sum: f64 = samples_ms.iter().sum();
    let avg_ms = if samples_ms.is_empty() {
        0.0
    } else {
        sum / samples_ms.len() as f64
    };
    let p50_ms = percentile(&samples_ms, 0.50);
    let p95_ms = percentile(&samples_ms, 0.95);
    let max_ms = *samples_ms.last().unwrap_or(&0.0);

    Ok(RenderReport {
        frames,
        scale,
        width,
        height,
        font_loaded: font.is_some(),
        avg_ms,
        p50_ms,
        p95_ms,
        max_ms,
    })
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn round3(v: f64) -> f64 {
    (v * 1_000.0).round() / 1_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soak_24h_passes_with_bounded_queues() {
        let report = run_soak(24);
        assert!(report.passed, "{:?}", report.failure);
        assert_eq!(report.steps, 24 * 3_600);
        assert!(report.usage_spans > 0);
        assert!(
            report.max_signals_per_step < 16,
            "unexpected signal burst: {}",
            report.max_signals_per_step
        );
    }

    #[test]
    fn render_bench_produces_valid_timings() {
        let report = run_render_bench(10, 1.0).unwrap();
        assert_eq!(report.frames, 10);
        assert!(report.width > 0 && report.height > 0);
        assert!(report.avg_ms >= 0.0);
        assert!(report.p95_ms >= report.p50_ms);
        assert!(report.max_ms >= report.p95_ms);
    }
}
