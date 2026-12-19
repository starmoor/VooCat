//! render：headless 把猫画成 PNG。不建窗口，SSH 会话里也能验渲染结果。
//! 子模块导航：参数解析与校验见 `render/args.rs`，命名姿态与内核采样见 `render/poses.rs`，道具与铭牌预览见 `render/props.rs`。

use std::{io, path::PathBuf};

use serde_json::{Value, json};
#[cfg(test)]
use whisker_core::behavior::PEEK_CUT_X;
use whisker_core::{
    paths::display_path,
    pose::{CAT_TOP, Pose},
    rig::RigPose,
};
use whisker_render::{
    bubble::SpeechBubble,
    cat,
    frame::{Frame, FrameDiagnostics},
    scene,
    text::Font,
};

use crate::{cli::Opts, pngutil::write_png};

mod args;
mod poses;
mod props;
#[cfg(test)]
mod tests;

use args::{
    bad_input, parse_breed_look, parse_bubble_kind, parse_frames, parse_nonneg, parse_occluders,
    parse_physique, parse_unit,
};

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
        if let Some((stage, default_t)) = poses::peek_box_stage(pose_name) {
            let (mut pose, param) =
                whisker_core::stage_prop::sample_peek_box(stage, t_val.unwrap_or(default_t));
            if force_flip {
                pose.flip = true;
            }
            let mut rig = RigPose::from_pose_with_physique(&pose, physique);
            rig.stage_prop = Some(whisker_core::stage_prop::StageProp::active(
                whisker_core::stage_prop::PropKind::PeekBox,
                param,
            ));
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
