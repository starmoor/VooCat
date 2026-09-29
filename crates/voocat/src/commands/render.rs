//! render：headless 把猫画成 PNG。不建窗口，SSH 会话里也能验渲染结果。

use std::{io, path::PathBuf};

use serde_json::json;
use whisker_core::paths::display_path;
use whisker_core::pose::Pose;
use whisker_render::{
    canvas::Canvas,
    cat::{self, Look},
    frame::Frame,
    props::{self, Package, Tag},
    text::Font,
};

use crate::{cli::Opts, pngutil::write_png};

/// 道具预览默认的格数。
const PROP_FRAMES: u32 = 6;
/// 每一格的逻辑边长，与猫的那块画布一致。
const CELL: f32 = 192.0;
/// 预览的道具，帮助文字里也列着这份名单。
const PROPS: &[&str] = &["package", "tag", "can", "waves"];

pub fn run(opts: &Opts, json: bool) -> io::Result<i32> {
    let out = PathBuf::from(opts.get("out").unwrap_or("voocat-render.png"));
    let scale = opts.scale().map_err(crate::cli::usage)?.unwrap_or(2.0);
    let frame = match opts.get("prop") {
        Some(prop) => render_prop(opts, prop, scale)?,
        None => match opts.get("say") {
            Some(text) => {
                let font = Font::load_system()?;
                whisker_render::scene::render(
                    &named_pose(opts.get("pose").unwrap_or("idle"))?,
                    &Look::orange(),
                    Some(text),
                    Some(&font),
                    scale,
                )?
                .frame
            }
            None => cat::render(
                &named_pose(opts.get("pose").unwrap_or("idle"))?,
                &Look::orange(),
                scale,
            )
            .ok_or_else(|| io::Error::other("渲染失败"))?,
        },
    };
    write_png(&frame, &out)?;
    let bounds = frame
        .opaque_bounds()
        .map(|(l, t, r, b)| json!([l, t, r, b]));
    if json {
        println!(
            "{}",
            json!({"ok": true, "path": display_path(&out), "width": frame.width, "height": frame.height, "opaque_bounds": bounds})
        );
    } else {
        println!("已输出 {}，{}x{}", out.display(), frame.width, frame.height);
    }
    Ok(0)
}

/// 把一个道具在一段动作里的样子并排画出来，用来在 Mac 上看效果。
/// 不给 `--t` 就按 `--frames` 把 0 到 1 均匀切开，给了就只画那一刻。
fn render_prop(opts: &Opts, prop: &str, scale: f32) -> io::Result<Frame> {
    let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidInput, what.to_string());
    let times: Vec<f32> = match opts.get("t") {
        Some(t) => vec![parse_unit(t, "--t")?],
        None => {
            let frames = match opts.get("frames") {
                Some(n) => n
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=12).contains(n))
                    .ok_or_else(|| bad("--frames 要是 1 到 12 的整数"))?,
                None => PROP_FRAMES,
            };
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
                props::draw_package(&mut cv, &look, package_at(*t), label, (ox, 0.0))
                    .ok_or_else(fail)?;
            }
            "tag" => {
                let name = opts.get("name").unwrap_or("团子");
                props::draw_tag(
                    &mut cv,
                    &look,
                    tag_at(*t),
                    name,
                    font.as_ref(),
                    (ox + CELL / 2.0, CELL / 2.0),
                )
                .ok_or_else(fail)?;
            }
            "can" => {
                let foot = (ox + CELL / 2.0, 150.0);
                props::draw_can(&mut cv, &look, foot).ok_or_else(fail)?;
                props::draw_string(
                    &mut cv,
                    &look,
                    (foot.0 + 12.0, foot.1 - 44.0),
                    (ox + CELL - 6.0, 34.0),
                    26.0,
                )
                .ok_or_else(fail)?;
            }
            "waves" => {
                // 相位与信号都跟着时刻走：前一半断线发灰，后一半接通发亮。
                props::draw_waves(&mut cv, (ox + CELL / 2.0, 150.0), *t, *t).ok_or_else(fail)?;
            }
            other => {
                return Err(bad(&format!("未知道具 {other}，可用：{}", PROPS.join(" "))));
            }
        }
    }
    Ok(cv.into_frame())
}

fn parse_unit(raw: &str, what: &str) -> io::Result<f32> {
    raw.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{what} 要是 0 到 1 之间的数"),
            )
        })
}

/// 第一幕里包裹的节奏，预览用：落下、落地压扁扬灰、晃两下、盖子弹开。`t` 从 0 走到 1。
fn package_at(t: f32) -> Package {
    let mut p = Package::default();
    if t < 0.35 {
        // 越落越快。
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

/// 刻下最后一个字的那一下，预览用：字从大缩小砸进去，牌子抖一下。`t` 从 0 走到 1。
fn tag_at(t: f32) -> Tag {
    Tag {
        engrave: t,
        tilt: (t * std::f32::consts::PI).sin() * 10.0,
    }
}

fn named_pose(name: &str) -> io::Result<Pose> {
    Ok(match name {
        "idle" => Pose::default(),
        "blink" => Pose {
            eye_open: 0.0,
            ..Pose::default()
        },
        "walk" => Pose {
            leg_dx: [5.0, -4.0, -5.0, 4.0],
            leg_lift: [2.0, 0.0, 0.0, 2.0],
            tail_wag: 30.0,
            body_dy: -1.5,
            ..Pose::default()
        },
        "look" => Pose {
            gaze_x: 1.0,
            gaze_y: -0.6,
            ..Pose::default()
        },
        "flip" => Pose {
            flip: true,
            ..Pose::default()
        },
        "squash" => Pose {
            body_squash: 0.7,
            head_dy: 4.0,
            head_tilt: 8.0,
            ..Pose::default()
        },
        "cover" => Pose {
            mode: whisker_core::pose::BodyMode::Sit,
            eye_open: 0.0,
            cover_eyes: 1.0,
            ..Pose::default()
        },
        "peek" => Pose {
            mode: whisker_core::pose::BodyMode::Sit,
            eye_open: 1.0,
            cover_eyes: 0.68,
            cover_peek: 1.0,
            ..Pose::default()
        },
        other => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("未知姿态 {other}，可用：idle blink walk look flip squash cover peek"),
            ));
        }
    })
}
