//! 确定性离线回放执行器与核心不变量校验器。

use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
};

use serde::Serialize;
use whisker_core::{
    apps::Category,
    behavior::Behavior,
    effect::Effect,
    event::Event,
    geom::{Point, Rect},
    perceive::WindowInfo,
    pomodoro::{PomodoroCommand, PomodoroConfig},
    pose::Pose,
    stats::Breed,
    time::MonoMs,
    world::World,
};

use super::dto::{
    FORMAT_VERSION, MAX_EVENTS, MAX_LINE_BYTES, ReplayEvent, ReplayHeader, ReplayRecord,
};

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

fn rect_from_array(arr: [i32; 4], label: &str) -> Result<Rect, String> {
    if arr[2] <= 0 || arr[3] <= 0 {
        return Err(format!("{label} 的宽和高必须大于 0：{arr:?}"));
    }
    Ok(Rect::new(arr[0], arr[1], arr[2], arr[3]))
}

fn build_world(header: &ReplayHeader) -> Result<World, String> {
    if header.version != FORMAT_VERSION {
        return Err(format!(
            "不支持的录制格式版本：{}（当前仅支持 {FORMAT_VERSION}）",
            header.version
        ));
    }
    if !header.scale.is_finite() || header.scale <= 0.0 || header.scale > 16.0 {
        return Err(format!("header 的 scale 非法：{}", header.scale));
    }
    if header.size[0] <= 0 || header.size[1] <= 0 {
        return Err(format!("header 的 size 必须大于 0：{:?}", header.size));
    }
    let work = rect_from_array(header.work, "header.work")?;
    let pos = Point::new(header.pos[0], header.pos[1]);
    let size = Point::new(header.size[0], header.size[1]);
    let mut world = World::new(pos, size, work, header.seed);
    world.set_window_terrain(header.window_terrain);
    let head_offset = Point::new(
        (129.0 * header.scale).round() as i32,
        (165.0 * header.scale).round() as i32,
    );
    world.handle(Event::Layout {
        size,
        work,
        areas: vec![work],
        head_offset,
        scale: header.scale,
    });
    if let Some(snap_dto) = &header.snapshot {
        let mut snap = world.snapshot();
        if let Some(breed_str) = snap_dto.breed.as_deref()
            && let Some(breed) = Breed::parse(breed_str)
        {
            snap.breed = breed;
        }
        if let Some(age) = snap_dto.age_months {
            snap.age_months = age;
        }
        if let Some(v) = snap_dto.hunger {
            snap.needs.hunger = v;
        }
        if let Some(v) = snap_dto.thirst {
            snap.needs.thirst = v;
        }
        if let Some(v) = snap_dto.fatigue {
            snap.needs.fatigue = v;
        }
        if let Some(v) = snap_dto.happiness {
            snap.needs.happiness = v;
        }
        world.restore(snap);
    }
    Ok(world)
}

fn convert_event(
    dto: ReplayEvent,
    world: &mut World,
    last_mono: &mut MonoMs,
    line_no: usize,
) -> Result<Event, String> {
    let bump = |mono_opt: Option<u64>, cur: &mut MonoMs| -> MonoMs {
        if let Some(ms) = mono_opt {
            *cur = MonoMs(ms);
        }
        *cur
    };
    match dto {
        ReplayEvent::Tick { now_ms } => {
            *last_mono = MonoMs(now_ms);
            Ok(Event::Tick { now: *last_mono })
        }
        ReplayEvent::Cursor { x, y, on_body } => Ok(Event::Cursor {
            pos: Point::new(x, y),
            on_body,
        }),
        ReplayEvent::DragStart { x, y } => Ok(Event::DragStart {
            pos: Point::new(x, y),
        }),
        ReplayEvent::DragMove { dx, dy } => Ok(Event::DragDelta { dx, dy }),
        ReplayEvent::DragEnd => Ok(Event::DragEnd),
        ReplayEvent::PasswordFocus { active, now_ms } => {
            let now = bump(now_ms, last_mono);
            Ok(Event::PasswordFocus {
                focused: active,
                now,
            })
        }
        ReplayEvent::Layout { work, areas, scale } => {
            if !scale.is_finite() || scale <= 0.0 || scale > 16.0 {
                return Err(format!("第 {line_no} 行 layout 的 scale 非法：{scale}"));
            }
            let work_rect = rect_from_array(work, "layout.work")?;
            let area_rects = if areas.is_empty() {
                vec![work_rect]
            } else {
                areas
                    .into_iter()
                    .map(|a| rect_from_array(a, "layout.areas"))
                    .collect::<Result<Vec<_>, _>>()?
            };
            let head_offset = Point::new(
                (129.0 * scale).round() as i32,
                (165.0 * scale).round() as i32,
            );
            Ok(Event::Layout {
                size: world.size,
                work: work_rect,
                areas: area_rects,
                head_offset,
                scale,
            })
        }
        ReplayEvent::Windows { windows } => {
            let mut out = Vec::with_capacity(windows.len());
            for w in windows {
                if w.cloaked {
                    continue;
                }
                let rect = rect_from_array(w.rect, "windows.rect")?;
                out.push(WindowInfo {
                    id: w.id,
                    pid: w.pid.max(1),
                    rect,
                    title: format!("win-{}", w.id),
                    app: "replay.exe".into(),
                    category: Category::Other,
                    minimized: w.minimized,
                    fullscreen: !w.minimized && w.fullscreen,
                });
            }
            Ok(Event::Windows(out))
        }
        ReplayEvent::Menu { index, now_ms } => {
            let now = bump(now_ms, last_mono);
            Ok(Event::Menu { item: index, now })
        }
        ReplayEvent::BubbleAck { now_ms } => {
            let now = bump(now_ms, last_mono);
            world.note_mono(now);
            Ok(Event::BubbleAck)
        }
        ReplayEvent::Pomodoro {
            action,
            focus_mins,
            break_mins,
            now_ms,
        } => {
            let now = bump(now_ms, last_mono);
            world.note_mono(now);
            let cmd = match action.as_str() {
                "start" => {
                    let cfg = match (focus_mins, break_mins) {
                        (Some(f), Some(b)) => PomodoroConfig::new(f, b),
                        (None, None) => PomodoroConfig::default(),
                        _ => {
                            return Err(format!(
                                "第 {line_no} 行 pomodoro start 必须同时提供 focus_mins 与 break_mins"
                            ));
                        }
                    };
                    PomodoroCommand::Start(cfg)
                }
                "pause" => PomodoroCommand::Pause,
                "resume" => PomodoroCommand::Resume,
                "skip" => PomodoroCommand::Skip,
                "stop" => PomodoroCommand::Stop,
                other => {
                    return Err(format!(
                        "第 {line_no} 行 pomodoro 的 action 不认识：{other:?}"
                    ));
                }
            };
            Ok(Event::Pomodoro(cmd))
        }
    }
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
