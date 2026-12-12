//! 零依赖静态 SVG 地形诊断图渲染器（纯字符串拼装，不含窗口标题或可执行路径）。

use std::io;

use serde_json::Value;
use whisker_core::{
    geom::{Point, Rect, floor_y},
    terrain::{
        MIN_STEP_HEIGHT, SurfaceId, TerrainMap, foot_off_y, scale_px, windows_before_backdrop,
    },
    time::MonoMs,
};

mod fixture;
use fixture::parse_fixture;

const DEFAULT_WORK: Rect = Rect::new(0, 0, 1920, 1040);
const DEFAULT_WIN_W: i32 = 192;
const DEFAULT_WIN_H: i32 = 288;
const CANVAS_PAD: f64 = 48.0;
const LEGEND_H: f64 = 92.0;

/// SVG 渲染后的几何统计摘要，供 CLI 汇总输出。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SvgSummary {
    pub windows: usize,
    pub occluders: usize,
    pub platforms: usize,
    pub svg: String,
}

/// 校验非空路径参数，`"-"` 表示 stdout。
pub(super) fn parse_svg_path<'a>(raw: Option<&'a str>, flag: &str) -> io::Result<Option<&'a str>> {
    match raw {
        None => Ok(None),
        Some("-") => Ok(Some("-")),
        Some(path) if path.trim().is_empty() => {
            Err(crate::cli::usage(format!("{flag} 路径不能为空")))
        }
        Some(path) => Ok(Some(path)),
    }
}

/// 转义 XML 文本与属性值中的 5 个保留字符。
pub(super) fn escape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// 格式化有限浮点坐标，若出现 `NaN`/`Inf` 直接返回错误。
fn fmt_num(v: f64) -> io::Result<String> {
    if !v.is_finite() {
        return Err(crate::cli::usage(format!("SVG 坐标出现非有限数值：{v}")));
    }
    let rounded = (v * 100.0).round() / 100.0;
    if (rounded.fract()).abs() < 1e-6 {
        Ok(format!("{rounded:.0}"))
    } else {
        Ok(format!("{rounded:.2}"))
    }
}

/// 将 `dump-terrain` 或 `sim-windows` JSON fixture 渲染为零依赖静态 SVG 地形诊断图。
pub(super) fn render_fixture_svg(parsed: &Value) -> io::Result<SvgSummary> {
    let (work, scale, windows, source) = parse_fixture(parsed)?;
    let win_w = scale_px(DEFAULT_WIN_W as f32, scale).max(1);
    let win_h = scale_px(DEFAULT_WIN_H as f32, scale).max(1);
    let cat_win = Rect::new(work.x, work.y, win_w, win_h);
    let mut terrain = TerrainMap::default();
    terrain.rebuild(0, work, cat_win, scale, &windows, MonoMs(0));

    let foot_off = foot_off_y(scale);
    let wf_y = floor_y(&work, &cat_win).saturating_add(foot_off);
    let area_top_stand = work.y.saturating_add(foot_off);
    let area_bottom_limit = wf_y.saturating_sub(scale_px(MIN_STEP_HEIGHT, scale));

    let occluders: Vec<Rect> = windows_before_backdrop(&windows, work, scale)
        .iter()
        .filter(|w| !w.minimized && !w.fullscreen && w.rect.w > 0 && w.rect.h > 0)
        .map(|w| w.rect)
        .filter(|r| {
            r.x < work.right() && r.right() > work.x && r.y < work.bottom() && r.bottom() > work.y
        })
        .collect();

    let svg_w = f64::from(work.w) + CANVAS_PAD * 2.0;
    let svg_h = f64::from(work.h) + CANVAS_PAD * 2.0 + LEGEND_H;
    let tx = |x: i32| f64::from(x - work.x) + CANVAS_PAD;
    let ty = |y: i32| f64::from(y - work.y) + CANVAS_PAD;

    let mut out = String::with_capacity(4096);
    out.push_str(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {} {}">"#,
        fmt_num(svg_w)?,
        fmt_num(svg_h)?,
        fmt_num(svg_w)?,
        fmt_num(svg_h)?,
    ));
    out.push('\n');
    let src_note = escape_xml(source.as_deref().unwrap_or("fixture"));
    out.push_str(&format!(
        "  <title>VooCat Terrain Diagnostic ({src_note})</title>\n"
    ));
    out.push_str(&format!(
        r##"  <rect x="0" y="0" width="{}" height="{}" fill="#0f172a"/>"##,
        fmt_num(svg_w)?,
        fmt_num(svg_h)?,
    ));
    out.push('\n');

    // 工作区 area 边框
    out.push_str(&format!(
        r##"  <g id="area"><rect x="{}" y="{}" width="{}" height="{}" fill="#1e293b" stroke="#94a3b8" stroke-width="2"/></g>"##,
        fmt_num(CANVAS_PAD)?,
        fmt_num(CANVAS_PAD)?,
        fmt_num(f64::from(work.w))?,
        fmt_num(f64::from(work.h))?,
    ));
    out.push('\n');

    // 底部剔除带 area_bottom_limit..work.bottom()
    let bl_y = ty(area_bottom_limit).clamp(CANVAS_PAD, CANVAS_PAD + f64::from(work.h));
    let bl_h = (CANVAS_PAD + f64::from(work.h) - bl_y).max(0.0);
    out.push_str(&format!(
        r##"  <g id="bottom-limit"><rect x="{}" y="{}" width="{}" height="{}" fill="#ef4444" fill-opacity="0.16"/><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="#f87171" stroke-width="1.5" stroke-dasharray="6,4"/><text x="{}" y="{}" fill="#fca5a5" font-family="monospace" font-size="12">bottom-limit y={} / min_jump_y={}</text></g>"##,
        fmt_num(CANVAS_PAD)?,
        fmt_num(bl_y)?,
        fmt_num(f64::from(work.w))?,
        fmt_num(bl_h)?,
        fmt_num(CANVAS_PAD)?,
        fmt_num(bl_y)?,
        fmt_num(CANVAS_PAD + f64::from(work.w))?,
        fmt_num(bl_y)?,
        fmt_num(CANVAS_PAD + 8.0)?,
        fmt_num((bl_y - 6.0).max(CANVAS_PAD + 14.0))?,
        area_bottom_limit,
        area_top_stand,
    ));
    out.push('\n');

    // 遮挡窗层 occluders（半透明，不含标题或进程路径）
    out.push_str("  <g id=\"occluders\">\n");
    for r in &occluders {
        let rx = r.x.max(work.x);
        let ry = r.y.max(work.y);
        let rr = r.right().min(work.right());
        let rb = r.bottom().min(work.bottom());
        if rr <= rx || rb <= ry {
            continue;
        }
        out.push_str(&format!(
            r##"    <rect x="{}" y="{}" width="{}" height="{}" fill="#64748b" fill-opacity="0.28" stroke="#94a3b8" stroke-opacity="0.55" stroke-width="1"/>"##,
            fmt_num(tx(rx))?,
            fmt_num(ty(ry))?,
            fmt_num(f64::from(rr - rx))?,
            fmt_num(f64::from(rb - ry))?,
        ));
        out.push('\n');
    }
    out.push_str("  </g>\n");

    // 平台顶边 raw（虚线）与 safe（高亮实线）
    let mut raw_buf = String::new();
    let mut safe_buf = String::new();
    let mut label_buf = String::new();
    for p in terrain.platforms() {
        let py = ty(p.y);
        let (rl, rr) = (tx(p.raw_l), tx(p.raw_r));
        let (sl, sr) = (tx(p.safe_l), tx(p.safe_r));
        raw_buf.push_str(&format!(
            r##"    <line x1="{}" y1="{}" x2="{}" y2="{}" stroke="#facc15" stroke-width="2" stroke-dasharray="6,4"/>"##,
            fmt_num(rl)?,
            fmt_num(py)?,
            fmt_num(rr)?,
            fmt_num(py)?,
        ));
        raw_buf.push('\n');
        let safe_color = if p.id.is_work_floor() {
            "#38bdf8"
        } else {
            "#22c55e"
        };
        safe_buf.push_str(&format!(
            r##"    <line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{safe_color}" stroke-width="4" stroke-linecap="round"/>"##,
            fmt_num(sl)?,
            fmt_num(py)?,
            fmt_num(sr)?,
            fmt_num(py)?,
        ));
        safe_buf.push('\n');
        let label = match p.id {
            SurfaceId::WorkFloor(i) => format!("work_floor:{i} stable"),
            SurfaceId::WindowTop { id, .. } => {
                let tag = if p.stable_since == MonoMs(0) {
                    "stable"
                } else {
                    "new"
                };
                format!("win:{id}#{} {tag}", p.seg)
            }
        };
        let label_esc = escape_xml(&label);
        let lx = sl.max(CANVAS_PAD + 4.0);
        let ly = (py - 8.0).max(CANVAS_PAD + 14.0);
        label_buf.push_str(&format!(
            r##"    <text x="{}" y="{}" fill="#e2e8f0" font-family="monospace" font-size="11">{label_esc}</text>"##,
            fmt_num(lx)?,
            fmt_num(ly)?,
        ));
        label_buf.push('\n');
    }
    out.push_str("  <g id=\"raw\">\n");
    out.push_str(&raw_buf);
    out.push_str("  </g>\n");
    out.push_str("  <g id=\"safe\">\n");
    out.push_str(&safe_buf);
    out.push_str("  </g>\n");
    out.push_str("  <g id=\"labels\">\n");
    out.push_str(&label_buf);
    out.push_str("  </g>\n");

    // 底部图例
    let ly = CANVAS_PAD + f64::from(work.h) + 28.0;
    let cat_pt = Point::new(win_w, win_h);
    out.push_str(&format!(
        "  <g id=\"legend\" font-family=\"monospace\" font-size=\"12\" fill=\"#cbd5e1\">\n\
         \x20   <rect x=\"{}\" y=\"{}\" width=\"16\" height=\"10\" fill=\"none\" stroke=\"#94a3b8\" stroke-width=\"2\"/>\n\
         \x20   <text x=\"{}\" y=\"{}\">area ({}x{} @ {}x)</text>\n\
         \x20   <rect x=\"{}\" y=\"{}\" width=\"16\" height=\"10\" fill=\"#64748b\" fill-opacity=\"0.35\" stroke=\"#94a3b8\"/>\n\
         \x20   <text x=\"{}\" y=\"{}\">occluders ({})</text>\n\
         \x20   <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#facc15\" stroke-width=\"2\" stroke-dasharray=\"6,4\"/>\n\
         \x20   <text x=\"{}\" y=\"{}\">raw</text>\n\
         \x20   <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#22c55e\" stroke-width=\"4\"/>\n\
         \x20   <text x=\"{}\" y=\"{}\">safe ({} platforms)</text>\n\
         \x20   <text x=\"{}\" y=\"{}\" fill=\"#fca5a5\">bottom-limit={} / min_jump_y={} / cat={}x{} / source={src_note}</text>\n\
         \x20 </g>\n",
        fmt_num(CANVAS_PAD)?, fmt_num(ly)?,
        fmt_num(CANVAS_PAD + 24.0)?, fmt_num(ly + 9.0)?, work.w, work.h, fmt_num(f64::from(scale))?,
        fmt_num(CANVAS_PAD + 240.0)?, fmt_num(ly)?,
        fmt_num(CANVAS_PAD + 264.0)?, fmt_num(ly + 9.0)?, occluders.len(),
        fmt_num(CANVAS_PAD + 410.0)?, fmt_num(ly + 5.0)?, fmt_num(CANVAS_PAD + 432.0)?, fmt_num(ly + 5.0)?,
        fmt_num(CANVAS_PAD + 440.0)?, fmt_num(ly + 9.0)?,
        fmt_num(CANVAS_PAD + 490.0)?, fmt_num(ly + 5.0)?, fmt_num(CANVAS_PAD + 512.0)?, fmt_num(ly + 5.0)?,
        fmt_num(CANVAS_PAD + 520.0)?, fmt_num(ly + 9.0)?, terrain.platforms().len(),
        fmt_num(CANVAS_PAD)?, fmt_num(ly + 34.0)?, area_bottom_limit, area_top_stand, cat_pt.x, cat_pt.y,
    ));
    out.push_str("</svg>\n");

    Ok(SvgSummary {
        windows: windows.len(),
        occluders: occluders.len(),
        platforms: terrain.platforms().len(),
        svg: out,
    })
}

#[cfg(test)]
mod tests;
