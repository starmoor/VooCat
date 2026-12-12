//! 离线回放记录到内核 `World` 与 `Event` 的校验与转换。

use whisker_core::{
    apps::Category,
    event::Event,
    geom::{Point, Rect},
    perceive::WindowInfo,
    pomodoro::{PomodoroCommand, PomodoroConfig},
    stats::Breed,
    time::MonoMs,
    world::World,
};

use super::super::dto::{FORMAT_VERSION, ReplayEvent, ReplayHeader};

pub(super) fn rect_from_array(arr: [i32; 4], label: &str) -> Result<Rect, String> {
    if arr[2] <= 0 || arr[3] <= 0 {
        return Err(format!("{label} 的宽和高必须大于 0：{arr:?}"));
    }
    Ok(Rect::new(arr[0], arr[1], arr[2], arr[3]))
}

pub(super) fn build_world(header: &ReplayHeader) -> Result<World, String> {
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

pub(super) fn convert_event(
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
