//! 控制通道的截图与窗口抓帧命令（`shot`/`frame`）及矩形裁剪辅助函数。

use std::path::PathBuf;

use serde_json::{Value, json};
use whisker_core::{geom::Rect, paths::display_path};

use super::{App, error};

/// 截窗口周围一圈屏幕。范围裁在所在显示器里。
pub(super) fn shot(app: &mut App, path: Option<PathBuf>, padding: i32) -> Value {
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
pub(super) fn frame(app: &mut App, path: Option<PathBuf>) -> Value {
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
pub(super) fn clip(a: Rect, b: Rect) -> Option<Rect> {
    let l = a.x.max(b.x);
    let t = a.y.max(b.y);
    let r = a.right().min(b.right());
    let bottom = a.bottom().min(b.bottom());
    (r > l && bottom > t).then(|| Rect::new(l, t, r.saturating_sub(l), bottom.saturating_sub(t)))
}

pub(in crate::runtime) fn rect_json(r: Rect) -> Value {
    json!({"x": r.x, "y": r.y, "w": r.w, "h": r.h})
}
