//! bench 单帧渲染耗时基准：对代表性姿态与气泡先热身，再统计耗时分布。

use std::{hint::black_box, io, time::Instant};

use whisker_core::pose::{BodyMode, Pose};
use whisker_render::{cat::Look, scene, text::Font};

use super::RenderReport;

/// 渲染基准热身帧数，避免首帧字形/分配器冷启动扭曲 P95/Max。
const WARMUP_FRAMES: usize = 2;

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
