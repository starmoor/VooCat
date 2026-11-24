//! render：headless 把猫画成 PNG。不建窗口，SSH 会话里也能验渲染结果。
//! 子模块导航：命名姿态与内核采样见 `render/poses.rs`，道具与铭牌预览见 `render/props.rs`。

use std::{io, path::PathBuf};

use serde_json::{Value, json};
use whisker_core::{
    behavior::{OccluderStyle, PEEK_CUT_X, WindowOccluder},
    geom::Rect,
    paths::display_path,
    pose::{CAT_TOP, Pose, SCENE_SIZE},
    rig::{DEFAULT_WEIGHT, Physique, RigPose},
    stats::{BREEDS, Breed, DEFAULT_AGE_MONTHS, MAX_AGE_MONTHS, MIN_AGE_MONTHS},
};
use whisker_render::{
    bubble::{BubbleKind, SpeechBubble},
    cat::{self, Look},
    frame::{Frame, FrameDiagnostics},
    scene,
    text::Font,
};

use crate::{cli::Opts, pngutil::write_png};

mod poses;
mod props;
#[cfg(test)]
mod tests;

fn bad_input(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.into())
}

pub fn run(opts: &Opts, json: bool) -> io::Result<i32> {
    let out = PathBuf::from(opts.get("out").unwrap_or("voocat-render.png"));
    let scale = opts.scale().map_err(crate::cli::usage)?.unwrap_or(2.0);
    let (frame, bubble_overlap) = match opts.get("prop") {
        Some(prop) => (props::render_prop(opts, prop, scale)?, None),
        None => render_cat(opts, scale)?,
    };
    write_png(&frame, &out)?;
    if json {
        let diag = frame.diagnostics();
        println!(
            "{}",
            render_json(&out, frame.width, frame.height, diag, bubble_overlap)
        );
    } else {
        println!("已输出 {}，{}x{}", out.display(), frame.width, frame.height);
    }
    Ok(0)
}

fn render_cat(opts: &Opts, scale: f32) -> io::Result<(Frame, Option<bool>)> {
    let (occluders, force_flip) = parse_occluders(opts, scale)?;
    let look = parse_breed_look(opts)?;
    let physique = parse_physique(opts)?;
    let pose_name = opts
        .get("pose")
        .unwrap_or(if opts.get("peek-clip").is_some() {
            "window-peek"
        } else {
            "idle"
        });
    let t_opt = match opts.get("t") {
        Some(raw) => Some(parse_nonneg(raw, "--t")?),
        None => None,
    };
    let frames = parse_frames(opts, 1)?;
    if opts.get("frames").is_some() && frames > 1 && t_opt.is_some() {
        return Err(bad_input("--frames 与 --t 不能同时指定"));
    }
    let speech = opts.get("say");
    let bubble_kind = parse_bubble_kind(opts, speech.is_some())?;
    let font = match speech {
        Some(_) => Some(Font::load_system()?),
        None => None,
    };
    let render_rig_one = |rig: &RigPose| -> io::Result<(Frame, Option<bool>)> {
        if speech.is_some() || !occluders.is_empty() {
            let msg = speech.map(|text| SpeechBubble::new(text, bubble_kind));
            let sc = scene::render_rig_with_speech(
                rig,
                &look,
                msg,
                None,
                font.as_ref(),
                scale,
                &occluders,
            )?;
            let overlap = speech.map(|_| bubble_overlaps_cat(sc.bubble_tail));
            Ok((sc.frame, overlap))
        } else {
            let frame =
                cat::render_rig(rig, &look, scale).ok_or_else(|| io::Error::other("渲染失败"))?;
            Ok((frame, None))
        }
    };
    let sample_rig = |t_val: Option<f32>| -> io::Result<RigPose> {
        if let Some(theme) = poses::depart_theme(pose_name) {
            let ms = (t_val.unwrap_or(0.65).max(0.0) * 1000.0).round() as u64;
            let depart = whisker_core::depart::DepartState::at_ms_with_theme(ms, force_flip, theme);
            let mut pose = depart.pose(&Pose::default());
            pose.collar = whisker_core::pose::Collar::FishTag;
            let mut rig = RigPose::from_pose_with_physique(&pose, physique);
            rig.stage_prop = Some(depart.stage_prop());
            return Ok(rig);
        }
        if let Some(kind) = poses::interactive_prop_kind(pose_name) {
            let (mut pose, param) =
                whisker_core::stage_prop::sample_interactive_prop(kind, t_val.unwrap_or(0.45));
            if force_flip {
                pose.flip = true;
            }
            let mut rig = RigPose::from_pose_with_physique(&pose, physique);
            rig.stage_prop = Some(whisker_core::stage_prop::StageProp::active(kind, param));
            return Ok(rig);
        }
        let mut pose = poses::named_pose(pose_name, t_val)?;
        if force_flip {
            pose.flip = true;
        }
        Ok(RigPose::from_pose_with_physique(&pose, physique))
    };
    if frames == 1 {
        let rig = sample_rig(t_opt)?;
        return render_rig_one(&rig);
    }
    let span = poses::default_span_secs(pose_name);
    let mut cells = Vec::with_capacity(frames as usize);
    let mut any_overlap = None;
    for i in 0..frames {
        let t = span * (i as f32) / ((frames - 1) as f32);
        let rig = sample_rig(Some(t))?;
        let (cell, overlap) = render_rig_one(&rig)?;
        if let Some(ov) = overlap {
            any_overlap = Some(any_overlap.unwrap_or(false) || ov);
        }
        cells.push(cell);
    }
    Ok((stitch_horizontal(&cells), any_overlap))
}

fn stitch_horizontal(cells: &[Frame]) -> Frame {
    let cw = cells[0].width;
    let ch = cells[0].height;
    let total_w = cw.saturating_mul(cells.len() as u32);
    let mut out = Frame::empty(total_w, ch);
    let row_bytes = (cw as usize) * 4;
    let dst_stride = (total_w as usize) * 4;
    for (ci, cell) in cells.iter().enumerate() {
        let x_off = ci * row_bytes;
        for y in 0..ch as usize {
            let src = &cell.rgba[y * row_bytes..(y + 1) * row_bytes];
            let dst = &mut out.rgba[y * dst_stride + x_off..y * dst_stride + x_off + row_bytes];
            dst.copy_from_slice(src);
        }
    }
    out
}

fn parse_occluders(opts: &Opts, scale: f32) -> io::Result<(Vec<WindowOccluder>, bool)> {
    let occ_raw = opts.get("occluder");
    let peek_raw = opts.get("peek-clip");
    if occ_raw.is_some() && peek_raw.is_some() {
        return Err(bad_input("--occluder 与 --peek-clip 不能同时指定"));
    }
    let px = |v: f32| (v * scale).round() as i32;
    if let Some(raw) = peek_raw {
        let (side, style) = split_style(raw, "--peek-clip")?;
        let y = px(CAT_TOP);
        let h = px(SCENE_SIZE.1 - CAT_TOP);
        let (rect, flip) = match side {
            "right" => (Rect::new(0, y, px(PEEK_CUT_X), h), false),
            "left" => {
                let x = px(SCENE_SIZE.0 - PEEK_CUT_X);
                (Rect::new(x, y, px(PEEK_CUT_X), h), true)
            }
            other => {
                return Err(bad_input(format!(
                    "--peek-clip 方向不对：{other}，可用 left 或 right（可附 :hide 或 :shadow）"
                )));
            }
        };
        return Ok((vec![WindowOccluder { rect, style }], flip));
    }
    let Some(raw) = occ_raw else {
        return Ok((Vec::new(), false));
    };
    let (coords, style) = split_style(raw, "--occluder")?;
    let parts: Vec<&str> = coords.split(',').collect();
    if parts.len() != 4 {
        return Err(bad_input(
            "--occluder 格式为 x,y,w,h[:hide|shadow]（逻辑像素，基于 192×288 整窗）",
        ));
    }
    let mut vals = [0.0f32; 4];
    for (slot, part) in vals.iter_mut().zip(parts) {
        let v = part
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| bad_input(format!("--occluder 坐标非法：{part}")))?;
        *slot = v;
    }
    if vals[2] <= 0.0 || vals[3] <= 0.0 {
        return Err(bad_input("--occluder 的宽和高必须大于 0"));
    }
    let rect = Rect::new(px(vals[0]), px(vals[1]), px(vals[2]), px(vals[3]));
    Ok((vec![WindowOccluder { rect, style }], false))
}

fn split_style<'a>(raw: &'a str, flag: &str) -> io::Result<(&'a str, OccluderStyle)> {
    match raw.split_once(':') {
        None => Ok((raw.trim(), OccluderStyle::Hide)),
        Some((head, "hide")) => Ok((head.trim(), OccluderStyle::Hide)),
        Some((head, "shadow")) => Ok((head.trim(), OccluderStyle::Shadow)),
        Some((_, other)) => Err(bad_input(format!(
            "{flag} 样式不对：{other}，可用 hide 或 shadow"
        ))),
    }
}

fn parse_frames(opts: &Opts, default: u32) -> io::Result<u32> {
    match opts.get("frames") {
        Some(n) => n
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=12).contains(n))
            .ok_or_else(|| bad_input("--frames 要是 1 到 12 的整数")),
        None => Ok(default),
    }
}

fn bubble_overlaps_cat(bubble_tail: Option<(f32, f32)>) -> bool {
    bubble_tail.is_some_and(|(_, ty)| ty > CAT_TOP)
}

fn render_json(
    out: &std::path::Path,
    width: u32,
    height: u32,
    diag: FrameDiagnostics,
    bubble_overlap: Option<bool>,
) -> Value {
    let margins = diag
        .margins
        .map(|[l, t, r, b]| json!({"left": l, "top": t, "right": r, "bottom": b}));
    let [cl, ct, cr, cb] = diag.clipped;
    json!({
        "ok": true,
        "path": display_path(out),
        "width": width,
        "height": height,
        "opaque_bounds": diag.opaque_bounds,
        "margins": margins,
        "clipped": {"left": cl, "top": ct, "right": cr, "bottom": cb},
        "is_clipped": diag.is_clipped,
        "opaque_pixels": diag.opaque_pixels,
        "total_pixels": diag.total_pixels,
        "fill_ratio": (diag.fill_ratio * 1_000_000.0).round() / 1_000_000.0,
        "empty": diag.empty,
        "bubble_overlap": bubble_overlap,
    })
}

fn parse_unit(raw: &str, what: &str) -> io::Result<f32> {
    raw.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
        .ok_or_else(|| bad_input(format!("{what} 要是 0 到 1 之间的数")))
}

fn parse_bubble_kind(opts: &Opts, has_speech: bool) -> io::Result<BubbleKind> {
    let Some(raw) = opts.get("bubble-kind") else {
        return Ok(BubbleKind::Passive);
    };
    if !has_speech {
        return Err(bad_input("--bubble-kind 需要配合 --say 使用"));
    }
    BubbleKind::parse(raw)
        .ok_or_else(|| bad_input(format!("未知气泡档位 {raw}，可用：passive interactive ack")))
}

fn parse_breed_look(opts: &Opts) -> io::Result<Look> {
    match opts.get("breed") {
        None => Ok(Look::orange()),
        Some(raw) => Breed::parse(raw).map(Look::from_breed).ok_or_else(|| {
            let names: Vec<&str> = BREEDS.iter().map(|b| b.as_str()).collect();
            bad_input(format!("未知品种 {raw}，可用：{}", names.join(" ")))
        }),
    }
}

fn parse_physique(opts: &Opts) -> io::Result<Physique> {
    let age = match opts.get("age-months") {
        None => DEFAULT_AGE_MONTHS,
        Some(raw) => raw
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && (MIN_AGE_MONTHS..=MAX_AGE_MONTHS).contains(v))
            .ok_or_else(|| {
                bad_input(format!(
                    "--age-months 要是 {MIN_AGE_MONTHS} 到 {MAX_AGE_MONTHS} 之间的数"
                ))
            })?,
    };
    let weight = match opts.get("weight") {
        None => DEFAULT_WEIGHT,
        Some(raw) => raw
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
            .ok_or_else(|| bad_input("--weight 要是 0 到 100 之间的数"))?,
    };
    Ok(Physique::from_profile(age, weight))
}

fn parse_nonneg(raw: &str, what: &str) -> io::Result<f32> {
    raw.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 60.0)
        .ok_or_else(|| bad_input(format!("{what} 要是 0 到 60 之间的数")))
}
