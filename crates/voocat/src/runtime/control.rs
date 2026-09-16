//! 控制协议：命令行与实例之间的 JSON 行协议。请求与回复各一行，经 Platform 的控制通道走。
//! 请求形如 `{"cmd":"status"}`，回复一律带 `ok`，失败时带 `error`。
//! `sim-` 开头的命令是测试用的注入入口，往后的事件回放测试也从这里进。

use std::{io, path::PathBuf};

use serde_json::{Value, json};
use whisker_core::pose::Pose;
use whisker_core::{
    event::Event,
    geom::{Point, Rect},
    paths::display_path,
    time::MonoMs,
};

use super::App;

pub(super) enum Control {
    Status,
    Stop {
        reason: String,
    },
    Shot {
        path: Option<PathBuf>,
        padding: i32,
    },
    /// 把窗口合成后的样子存成 PNG。截不到桌面时的替代验证手段。
    Frame {
        path: Option<PathBuf>,
    },
    /// 测试用：把轮询到的光标位置替换成给定值，持续 `secs` 秒。
    SimCursor {
        pos: Point,
        secs: u64,
    },
    /// 测试用：从当前光标处模拟一次左键拖动。
    SimDrag {
        dx: i32,
        dy: i32,
    },
    /// 测试用：撤销光标覆盖。
    SimRelease,
}

pub(super) fn error(message: &str) -> Value {
    json!({ "ok": false, "error": message })
}

pub(super) fn parse(line: &str) -> Result<Control, String> {
    let value: Value = serde_json::from_str(line).map_err(|e| format!("请求不是 JSON：{e}"))?;
    match value.get("cmd").and_then(Value::as_str) {
        Some("status") => Ok(Control::Status),
        Some("stop") => Ok(Control::Stop {
            reason: value
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("stop 命令")
                .to_string(),
        }),
        Some("frame") => Ok(Control::Frame {
            path: value.get("path").and_then(Value::as_str).map(PathBuf::from),
        }),
        Some("shot") => Ok(Control::Shot {
            path: value.get("path").and_then(Value::as_str).map(PathBuf::from),
            padding: value
                .get("padding")
                .and_then(Value::as_i64)
                .unwrap_or(120)
                .clamp(0, 2000) as i32,
        }),
        Some("sim-cursor") => {
            let (Some(x), Some(y)) = (
                value.get("x").and_then(Value::as_i64),
                value.get("y").and_then(Value::as_i64),
            ) else {
                return Err("sim-cursor 需要 x 与 y".into());
            };
            Ok(Control::SimCursor {
                pos: Point::new(x as i32, y as i32),
                secs: value
                    .get("secs")
                    .and_then(Value::as_u64)
                    .unwrap_or(5)
                    .min(600),
            })
        }
        Some("sim-drag") => Ok(Control::SimDrag {
            dx: value.get("dx").and_then(Value::as_i64).unwrap_or(0) as i32,
            dy: value.get("dy").and_then(Value::as_i64).unwrap_or(0) as i32,
        }),
        Some("sim-release") => Ok(Control::SimRelease),
        other => Err(format!("未知命令 {other:?}")),
    }
}

pub(super) fn handle(app: &mut App, control: Control) -> Value {
    match control {
        Control::Status => status(app),
        Control::Stop { reason } => stop(app, &reason),
        Control::Shot { path, padding } => shot(app, path, padding),
        Control::Frame { path } => frame(app, path),
        Control::SimCursor { pos, secs } => {
            app.cursor_override = Some((pos, MonoMs(app.clock.mono().0 + secs * 1000)));
            json!({"ok": true, "until_ms": secs * 1000})
        }
        Control::SimDrag { dx, dy } => {
            let start = app
                .polled_cursor()
                .ok()
                .flatten()
                .unwrap_or_else(|| app.world.head_center());
            let mut feed = |event: Event| -> io::Result<()> {
                for effect in app.world.handle(event) {
                    app.execute(effect)?;
                }
                Ok(())
            };
            let outcome = feed(Event::DragStart { pos: start })
                .and_then(|()| {
                    // 分十步走，模拟真实的拖动过程。
                    for i in 1..=10 {
                        feed(Event::DragDelta {
                            dx: dx * i / 10 - dx * (i - 1) / 10,
                            dy: dy * i / 10 - dy * (i - 1) / 10,
                        })?;
                    }
                    Ok(())
                })
                .and_then(|()| feed(Event::DragEnd));
            match outcome {
                Ok(()) => json!({"ok": true, "x": app.world.pos.x, "y": app.world.pos.y}),
                Err(e) => error(&format!("模拟拖动出错：{e}")),
            }
        }
        Control::SimRelease => {
            app.cursor_override = None;
            json!({"ok": true})
        }
    }
}

fn status(app: &App) -> Value {
    let pose = app.world.pose(app.clock.mono());
    let rect = app.world.rect();
    let memory = match app.platform.memory() {
        Ok(m) => {
            json!({"working_set_bytes": m.working_set_bytes, "private_bytes": m.private_bytes})
        }
        Err(e) => json!({ "error": e.to_string() }),
    };
    let session = match app.platform.session() {
        Ok(s) => json!({"id": s.id, "interactive": s.interactive, "elevated": s.elevated}),
        Err(e) => json!({ "error": e.to_string() }),
    };
    let monitors: Vec<Value> = app
        .monitors
        .iter()
        .map(|m| json!({"bounds": rect_json(m.bounds), "work": rect_json(m.work), "primary": m.primary}))
        .collect();
    json!({
        "ok": true,
        "id": app.id,
        "pid": std::process::id(),
        "version": crate::cli::VERSION,
        "platform": app.platform.name(),
        "uptime_ms": app.clock.mono().0.saturating_sub(app.started.0),
        "frames": app.frames,
        "scale": app.scale,
        "rect": rect_json(rect),
        "work": rect_json(app.world.work()),
        "click_through": app.world.click_through(),
        "monitor": app.monitor,
        "pose": pose_json(&pose),
        "memory": memory,
        "session": session,
        "monitors": monitors,
        "log": app.log_path,
    })
}

fn stop(app: &mut App, reason: &str) -> Value {
    let effects = app.world.handle(Event::Quit {
        reason: reason.to_string(),
    });
    let mut failed = None;
    for effect in effects {
        if let Err(e) = app.execute(effect) {
            failed = Some(e.to_string());
        }
    }
    match failed {
        Some(e) => error(&format!("退出途中出错：{e}")),
        None => json!({"ok": true, "stopping": true}),
    }
}

/// 截窗口周围一圈屏幕。范围裁在所在显示器里。
fn shot(app: &mut App, path: Option<PathBuf>, padding: i32) -> Value {
    let monitor = match app.monitors.get(app.monitor) {
        Some(m) => m.bounds,
        None => return error("不知道窗口在哪块显示器上"),
    };
    let want = app.world.rect().inflated(padding);
    let clipped = clip(want, monitor);
    let Some(region) = clipped else {
        return error("截取区域为空");
    };
    let frame = match app.platform.capture_region(region) {
        Ok(frame) => frame,
        Err(e) => return error(&format!("截屏失败：{e}")),
    };
    let path = path.unwrap_or_else(|| {
        app.dirs
            .home
            .join("shots")
            .join(format!("{}-{}.png", app.id, app.clock.unix().0))
    });
    if let Err(e) = crate::pngutil::write_png(&frame, &path) {
        return error(&format!("截图写盘失败：{e}"));
    }
    app.logger
        .info("control", &format!("截图存到 {}", display_path(&path)));
    json!({
        "ok": true,
        "path": display_path(&path),
        "width": frame.width,
        "height": frame.height,
        "region": rect_json(region),
    })
}

/// 让窗口交出自己合成后的内容并存盘。
fn frame(app: &mut App, path: Option<PathBuf>) -> Value {
    let Some(surface) = app.surface.as_ref() else {
        return error("headless 实例没有窗口");
    };
    let captured = match surface.snapshot() {
        Ok(captured) => captured,
        Err(e) => return error(&format!("抓取窗口内容失败：{e}")),
    };
    let path = path.unwrap_or_else(|| {
        app.dirs
            .home
            .join("shots")
            .join(format!("{}-frame-{}.png", app.id, app.clock.unix().0))
    });
    if let Err(e) = crate::pngutil::write_png(&captured, &path) {
        return error(&format!("写盘失败：{e}"));
    }
    json!({
        "ok": true,
        "path": display_path(&path),
        "width": captured.width,
        "height": captured.height,
    })
}

/// 两个矩形的交集，不相交时返回 None。
fn clip(a: Rect, b: Rect) -> Option<Rect> {
    let l = a.x.max(b.x);
    let t = a.y.max(b.y);
    let r = a.right().min(b.right());
    let bottom = a.bottom().min(b.bottom());
    (r > l && bottom > t).then(|| Rect::new(l, t, r - l, bottom - t))
}

fn rect_json(r: Rect) -> Value {
    json!({"x": r.x, "y": r.y, "w": r.w, "h": r.h})
}

fn pose_json(p: &Pose) -> Value {
    json!({"flip": p.flip, "eye_open": p.eye_open, "gaze_x": p.gaze_x, "gaze_y": p.gaze_y})
}
