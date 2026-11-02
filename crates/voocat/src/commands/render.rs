//! render：headless 把猫画成 PNG。不建窗口，SSH 会话里也能验渲染结果。
//! 子模块导航：命名姿态与内核采样封装见 `render/poses.rs`。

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
    canvas::Canvas,
    cat::{self, Look},
    frame::{Frame, FrameDiagnostics},
    props::{self, Package, Tag},
    scene,
    text::Font,
};

use crate::{cli::Opts, pngutil::write_png};

mod poses;

/// 道具预览默认的格数。
const PROP_FRAMES: u32 = 6;
/// 每一格的逻辑边长，与猫的那块画布一致。
const CELL: f32 = 192.0;
/// 预览的道具，帮助文字里也列着这份名单。
const PROPS: &[&str] = &["package", "tag", "tag-erase", "waves", "onboard-nameplate"];

fn bad_input(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.into())
}

pub fn run(opts: &Opts, json: bool) -> io::Result<i32> {
    let out = PathBuf::from(opts.get("out").unwrap_or("voocat-render.png"));
    let scale = opts.scale().map_err(crate::cli::usage)?.unwrap_or(2.0);
    let (frame, bubble_overlap) = match opts.get("prop") {
        Some(prop) => (render_prop(opts, prop, scale)?, None),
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

/// 把一个道具在一段动作里的样子并排画出来，用来在 Mac 上看效果。
/// 不给 `--t` 就按 `--frames` 把 0 到 1 均匀切开，给了就只画那一刻。
fn render_prop(opts: &Opts, prop: &str, scale: f32) -> io::Result<Frame> {
    if prop == "onboard-nameplate" {
        return render_onboard_nameplate(opts, scale);
    }
    let times: Vec<f32> = match opts.get("t") {
        Some(t) => vec![parse_unit(t, "--t")?],
        None => {
            let frames = parse_frames(opts, PROP_FRAMES)?;
            (0..frames).map(|i| i as f32 / frames as f32).collect()
        }
    };
    let look = Look::orange();
    let font = Font::load_system().ok();
    let width = u32::try_from(times.len()).unwrap_or(1) * CELL as u32;
    let mut cv =
        Canvas::new(width, CELL as u32, scale).ok_or_else(|| io::Error::other("画布尺寸非法"))?;
    for (i, t) in times.iter().enumerate() {
        let ox = i as f32 * CELL;
        let fail = || io::Error::other("道具没画出来");
        match prop {
            "package" => {
                let label = font.as_ref().map(|font| (font, "喵星寄"));
                let note = font.as_ref().map(|font| (font, "橘猫\n1岁"));
                props::draw_package(&mut cv, &look, package_at(*t), label, note, (ox, 0.0))
                    .ok_or_else(fail)?;
            }
            "tag" | "tag-erase" => {
                let name = opts.get("name").unwrap_or("团子");
                let tag = if prop == "tag-erase" {
                    Tag {
                        engrave: 1.0,
                        tilt: -(*t * std::f32::consts::PI).sin() * 3.5,
                        erase: *t,
                        dimmed: false,
                    }
                } else {
                    tag_at(*t)
                };
                props::draw_tag(
                    &mut cv,
                    &look,
                    tag,
                    name,
                    font.as_ref(),
                    (ox + CELL / 2.0, CELL / 2.0),
                )
                .ok_or_else(fail)?;
            }
            "waves" => {
                let tip = (ox + CELL / 2.0, 150.0);
                props::draw_antenna_star(&mut cv, &look, tip, *t, *t, *t > 0.25)
                    .ok_or_else(fail)?;
                props::draw_waves(&mut cv, (tip.0, tip.1 - 4.0), *t, *t).ok_or_else(fail)?;
            }
            other => {
                return Err(bad_input(format!(
                    "未知道具 {other}，可用：{}",
                    PROPS.join(" ")
                )));
            }
        }
    }
    Ok(cv.into_frame())
}

/// 渲染开箱第三幕整窗（192×288）：猫后展开包裹 + 坐姿仰望小猫 + 鱼形铭牌直接刻字。
fn render_onboard_nameplate(opts: &Opts, scale: f32) -> io::Result<Frame> {
    use whisker_core::{
        onboard::{OnboardVisual, PackageVisual, TagVisual},
        pose::{BodyMode, Emotion},
    };
    let engrave = match opts.get("t") {
        Some(t) => parse_unit(t, "--t")?,
        None => 0.55,
    };
    let name = opts.get("name").unwrap_or("团子");
    let look = parse_breed_look(opts)?;
    let font = Font::load_system().ok();
    let pose = Pose {
        mode: BodyMode::Sit,
        emotion: Emotion::Curious,
        gaze_y: -0.75,
        ear_l: 4.0,
        ear_r: 4.0,
        ..Pose::default()
    };
    let onboard = OnboardVisual {
        show_cat: true,
        package: Some(PackageVisual {
            lift: 0.0,
            squash: 1.0,
            tilt: 0.0,
            open: 1.0,
            dust: 0.0,
            offset_x: -36.0,
            show_label: true,
            note: Some("橘猫\n1岁".to_string()),
            in_front_of_cat: false,
        }),
        tag: Some(TagVisual {
            name: name.to_string(),
            engrave,
            tilt: if engrave < 1.0 {
                (engrave * std::f32::consts::PI * 2.0).sin() * 4.0
            } else {
                0.0
            },
            erase: 1.0,
            dimmed: false,
            caret_on: true,
        }),
        call: None,
    };
    let sc = scene::render_with_onboard(&pose, &look, None, Some(&onboard), font.as_ref(), scale)?;
    Ok(sc.frame)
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

fn package_at(t: f32) -> Package {
    let mut p = Package::default();
    if t < 0.35 {
        let left = 1.0 - t / 0.35;
        p.lift = 150.0 * left * left;
    } else if t < 0.52 {
        let k = (t - 0.35) / 0.17;
        p.squash = 1.0 - 0.28 * (k * std::f32::consts::PI).sin();
        p.dust = 1.0 - k;
    } else if t < 0.78 {
        let k = (t - 0.52) / 0.26;
        p.tilt = (k * std::f32::consts::TAU * 2.0).sin() * 7.0 * (1.0 - k);
    } else {
        p.open = (t - 0.78) / 0.22;
    }
    p
}

fn tag_at(t: f32) -> Tag {
    Tag {
        engrave: t,
        tilt: (t * std::f32::consts::PI).sin() * 10.0,
        erase: 1.0,
        dimmed: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(args: &[&str]) -> Opts {
        Opts::parse(
            args,
            &[
                "out",
                "scale",
                "pose",
                "say",
                "bubble-kind",
                "prop",
                "frames",
                "t",
                "name",
                "occluder",
                "peek-clip",
                "breed",
                "age-months",
                "weight",
            ],
            &[],
        )
        .unwrap()
    }

    #[test]
    fn render_json_reports_diagnostics_and_bubble_overlap() {
        let mut frame = Frame::empty(10, 8);
        frame.rgba[(2 * 10 + 1) * 4 + 3] = 255;
        frame.rgba[(5 * 10 + 9) * 4 + 3] = 255;
        let v = render_json(
            std::path::Path::new("out.png"),
            frame.width,
            frame.height,
            frame.diagnostics(),
            Some(bubble_overlaps_cat(Some((96.0, CAT_TOP + 2.0)))),
        );
        assert_eq!(v["ok"], true);
        assert_eq!(v["opaque_bounds"], json!([1, 2, 9, 5]));
        assert_eq!(v["is_clipped"], true);
        assert_eq!(v["bubble_overlap"], true);
        assert!(!bubble_overlaps_cat(Some((96.0, CAT_TOP))));
    }

    #[test]
    fn headless_peek_clip_and_fixed_shadow_and_strip() {
        let (plain, _) = render_cat(
            &opts(&["--pose", "window-peek", "--occluder", "0,0,1,1"]),
            1.0,
        )
        .unwrap();
        let (clipped, _) = render_cat(&opts(&["--peek-clip", "right"]), 1.0).unwrap();
        assert_eq!((clipped.width, clipped.height), (192, 288));
        let cut = PEEK_CUT_X as usize;
        // 被窗遮挡的左侧猫身区域应全部清零。
        for y in (CAT_TOP as usize)..288 {
            for x in 0..cut {
                assert_eq!(clipped.rgba[(y * 192 + x) * 4 + 3], 0);
            }
        }
        // 右侧探出的头部应保持与未裁剪一致且非空。
        let mut exposed = 0usize;
        for y in (CAT_TOP as usize)..220 {
            for x in cut..192 {
                let i = (y * 192 + x) * 4;
                assert_eq!(&clipped.rgba[i..i + 4], &plain.rgba[i..i + 4]);
                if clipped.rgba[i + 3] > 0 {
                    exposed += 1;
                }
            }
        }
        assert!(exposed > 100, "探头露出像素过少：{exposed}");

        // 固定暗影剪影在被遮挡躯干处应呈半透明暗色。
        let (shadowed, _) = render_cat(&opts(&["--peek-clip", "right:shadow"]), 1.0).unwrap();
        let mut shaded = 0usize;
        for y in (CAT_TOP as usize)..288 {
            for x in 0..cut {
                let a = shadowed.rgba[(y * 192 + x) * 4 + 3];
                if a > 0 {
                    assert!(a < 120, "固定穿窗阴影 alpha 过高：{a}");
                    shaded += 1;
                }
            }
        }
        assert!(shaded > 100, "固定穿窗阴影像素过少：{shaded}");

        // 多帧条带应输出 4 倍宽度。
        let (strip, _) = render_cat(&opts(&["--pose", "walk", "--frames", "4"]), 1.0).unwrap();
        assert_eq!((strip.width, strip.height), (192 * 4, 192));
    }

    #[test]
    fn peek_clip_and_occluder_validate_usage() {
        assert!(render_cat(&opts(&["--peek-clip", "up"]), 1.0).is_err());
        assert!(render_cat(&opts(&["--occluder", "1,2,3"]), 1.0).is_err());
        assert!(render_cat(&opts(&["--occluder", "0,0,0,10"]), 1.0).is_err());
        assert!(
            render_cat(
                &opts(&["--peek-clip", "left", "--occluder", "0,0,10,10"]),
                1.0
            )
            .is_err()
        );
        assert!(
            render_cat(
                &opts(&["--pose", "walk", "--frames", "4", "--t", "0.2"]),
                1.0
            )
            .is_err()
        );
        assert!(render_cat(&opts(&["--breed", "alien"]), 1.0).is_err());
        assert!(render_cat(&opts(&["--age-months", "1"]), 1.0).is_err());
        assert!(render_cat(&opts(&["--weight", "150"]), 1.0).is_err());
        assert!(render_cat(&opts(&["--bubble-kind", "ack"]), 1.0).is_err());
        assert!(render_cat(&opts(&["--say", "喵", "--bubble-kind", "loud"]), 1.0).is_err());
        let (calico, _) = render_cat(&opts(&["--breed", "calico", "--weight", "90"]), 1.0).unwrap();
        let (base, _) = render_cat(&opts(&[]), 1.0).unwrap();
        assert_ne!(calico.rgba, base.rgba);
    }
}
