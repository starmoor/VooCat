//! 确定性离线回放执行器与核心不变量校验器。
//! 子模块导航：记录校验与事件转换 `convert`。

mod convert;

use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
};

use serde::Serialize;
use whisker_core::{behavior::Behavior, effect::Effect, pose::Pose, time::MonoMs, world::World};

use super::dto::{MAX_EVENTS, MAX_LINE_BYTES, ReplayRecord};
use convert::{build_world, convert_event};

/// 离线回放选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplayOptions {
    /// 最多回放的事件条数（`None` 表示回放全部）。
    pub max_steps: Option<usize>,
    /// 是否每拍校验核心不变量（默认开启）。
    pub check_invariants: bool,
}

impl Default for ReplayOptions {
    fn default() -> Self {
        Self {
            max_steps: None,
            check_invariants: true,
        }
    }
}

/// 结构化回放报告（同一输入连续回放结果完全一致）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReplayReport {
    pub ok: bool,
    pub events_processed: usize,
    pub effects_emitted: usize,
    pub final_pos: [i32; 2],
    pub final_behavior: String,
    pub speech_count: usize,
    pub pomodoro_phase: String,
    pub violations: Vec<String>,
}

/// 按 `MAX_LINE_BYTES` 上限安全读取一行 UTF-8 文本，避免超长行触发 OOM。
fn read_bounded_line(
    reader: &mut impl BufRead,
    buf: &mut Vec<u8>,
    line_no: usize,
) -> Result<Option<String>, String> {
    buf.clear();
    loop {
        let available = reader
            .fill_buf()
            .map_err(|e| format!("第 {line_no} 行读取失败：{e}"))?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            break;
        }
        if let Some(nl) = available.iter().position(|&b| b == b'\n') {
            if buf.len() + nl + 1 > MAX_LINE_BYTES {
                return Err(format!("第 {line_no} 行超过单行上限 {MAX_LINE_BYTES} 字节"));
            }
            buf.extend_from_slice(&available[..nl]);
            reader.consume(nl + 1);
            break;
        }
        if buf.len() + available.len() > MAX_LINE_BYTES {
            return Err(format!("第 {line_no} 行超过单行上限 {MAX_LINE_BYTES} 字节"));
        }
        buf.extend_from_slice(available);
        let n = available.len();
        reader.consume(n);
    }
    if buf.ends_with(b"\r") {
        buf.pop();
    }
    String::from_utf8(buf.clone())
        .map(Some)
        .map_err(|e| format!("第 {line_no} 行不是合法 UTF-8：{e}"))
}

fn pose_is_finite(p: &Pose) -> bool {
    let scalars = [
        p.body_dx,
        p.body_dy,
        p.body_squash,
        p.head_dx,
        p.head_dy,
        p.head_tilt,
        p.ear_l,
        p.ear_r,
        p.eye_open,
        p.eye_l,
        p.eye_r,
        p.brow_press,
        p.brow_tilt,
        p.lower_lid,
        p.gaze_x,
        p.gaze_y,
        p.blush,
        p.tail_lift,
        p.tail_wag,
        p.cover_eyes,
        p.cover_peek,
        p.face_groom,
        p.hind_antenna,
        p.head_dip,
        p.tongue_out,
        p.mouth_open,
        p.lick_phase,
        p.paw_spread,
        p.pupil_scale,
        p.fur_puff,
        p.spine_arch,
        p.spine_stretch,
        p.limb_stretch,
        p.neck_stretch,
        p.body_tilt,
        p.dangle,
        p.ground_alpha,
        p.landing_dust,
        p.panic_run,
        p.dizzy,
        p.dizzy_phase,
    ];
    scalars.iter().all(|v| v.is_finite())
        && p.leg_dx.iter().all(|v| v.is_finite())
        && p.leg_lift.iter().all(|v| v.is_finite())
        && p.paw_lift.iter().all(|v| v.is_finite())
}

fn check_invariants(world: &World, now: MonoMs, step: usize, violations: &mut Vec<String>) {
    // 1. 非拖拽状态下窗口位置保持在工作区合法范围内。
    if world.behavior() != Behavior::Held {
        let area = world.area();
        let size = world.size;
        if area.w >= size.x && area.h >= size.y {
            let out_of_bounds = world.pos.x < area.x
                || world.pos.y < area.y
                || world.pos.x + size.x > area.right()
                || world.pos.y + size.y > area.bottom();
            if out_of_bounds {
                violations.push(format!(
                    "step {step}: 位置 {:?} 越出工作区 {:?}",
                    world.pos, area
                ));
            }
        }
    }
    // 2. 密码框聚焦期间不得泄露非隐私气泡。
    if world.perception().password_focus
        && let Some((text, _)) = world.speech_bubble(now)
    {
        violations.push(format!("step {step}: 密码框聚焦期间泄露气泡：{text:?}"));
    }
    // 3. 采样 Pose 所有浮点坐标有限（无 NaN/Inf）。
    let pose = world.pose(now);
    if !pose_is_finite(&pose) {
        violations.push(format!("step {step}: Pose 存在非有限浮点坐标"));
    }
}

/// 从文件路径执行确定性离线回放。
pub fn run_replay(path: &Path, opts: ReplayOptions) -> Result<ReplayReport, String> {
    let file = File::open(path).map_err(|e| format!("打不开回放文件 {}：{e}", path.display()))?;
    run_replay_reader(BufReader::new(file), opts)
}

/// 从任意 `BufRead` 流执行确定性离线回放。
pub fn run_replay_reader(
    mut reader: impl BufRead,
    opts: ReplayOptions,
) -> Result<ReplayReport, String> {
    let mut line_buf = Vec::new();
    let mut line_no = 0usize;

    // 跳过前导空行，首条有效记录必须是 header。
    let header = loop {
        line_no += 1;
        let Some(line) = read_bounded_line(&mut reader, &mut line_buf, line_no)? else {
            return Err("回放文件为空，缺少首行 header".into());
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let rec: ReplayRecord =
            serde_json::from_str(trimmed).map_err(|e| format!("第 {line_no} 行解析失败：{e}"))?;
        match rec {
            ReplayRecord::Header(h) => break h,
            ReplayRecord::Event(_) => {
                return Err(format!(
                    "第 {line_no} 行缺失 header：首行必须是 header 记录"
                ));
            }
        }
    };

    let mut world = build_world(&header)?;
    let mut last_mono = MonoMs(0);
    let mut events_processed = 0usize;
    let mut effects_emitted = 0usize;
    let mut speech_count = 0usize;
    let mut prev_bubble: Option<String> = None;
    let mut violations = Vec::new();

    while let Some(line) = {
        line_no += 1;
        read_bounded_line(&mut reader, &mut line_buf, line_no)?
    } {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if opts
            .max_steps
            .is_some_and(|limit| events_processed >= limit)
        {
            break;
        }
        if events_processed >= MAX_EVENTS {
            return Err(format!("事件总数超过上限 {MAX_EVENTS}"));
        }
        let rec: ReplayRecord =
            serde_json::from_str(trimmed).map_err(|e| format!("第 {line_no} 行解析失败：{e}"))?;
        let dto_event = match rec {
            ReplayRecord::Event(ev) => ev,
            ReplayRecord::Header(_) => {
                return Err(format!("第 {line_no} 行出现重复 header"));
            }
        };
        let core_event = convert_event(dto_event, &mut world, &mut last_mono, line_no)?;
        let effects = world.handle(core_event);
        events_processed += 1;
        effects_emitted += effects.len();
        let speak_fx = effects
            .iter()
            .filter(|e| matches!(e, Effect::Speak { .. }))
            .count();
        speech_count += speak_fx;

        let cur_bubble = world.speech(last_mono).map(str::to_string);
        if speak_fx == 0 && cur_bubble.is_some() && cur_bubble != prev_bubble {
            speech_count += 1;
        }
        prev_bubble = cur_bubble;

        if opts.check_invariants {
            check_invariants(&world, last_mono, events_processed, &mut violations);
        }
    }

    let pomodoro_phase = world.pomodoro_status(last_mono).phase.as_str().to_string();
    Ok(ReplayReport {
        ok: violations.is_empty(),
        events_processed,
        effects_emitted,
        final_pos: [world.pos.x, world.pos.y],
        final_behavior: world.behavior().label().to_string(),
        speech_count,
        pomodoro_phase,
        violations,
    })
}
