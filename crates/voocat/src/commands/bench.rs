//! bench：headless 性能剖析与 24 小时模拟稳定性压测。
//! 不建窗口、不连网络，验证长时间推进无 panic、队列有界、姿态与数值有限，并测单帧渲染耗时。
//! 子模块导航：24 小时虚拟长跑压测与不变量校验 `soak`，单帧渲染耗时基准 `render`。

use std::io;

use serde_json::json;

use crate::{
    cli::{Opts, usage},
    commands::default_platform,
};

mod render;
mod soak;
pub use render::run_render_bench;
pub use soak::run_soak;

const DEFAULT_HOURS: u64 = 24;
const MAX_HOURS: u64 = 168;
const DEFAULT_FRAMES: usize = 120;
const MAX_FRAMES: usize = 2000;
const MIN_SCALE: f32 = 0.25;
const MAX_BENCH_SCALE: f32 = 4.0;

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
