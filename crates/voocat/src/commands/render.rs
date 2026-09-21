//! render：headless 把猫画成 PNG。不建窗口，SSH 会话里也能验渲染结果。

use std::{io, path::PathBuf};

use serde_json::json;
use whisker_core::paths::display_path;
use whisker_core::pose::Pose;
use whisker_render::{
    cat::{self, Look},
    text::Font,
};

use crate::{cli::Opts, pngutil::write_png};

pub fn run(opts: &Opts, json: bool) -> io::Result<i32> {
    let out = PathBuf::from(opts.get("out").unwrap_or("voocat-render.png"));
    let scale = opts.scale().map_err(crate::cli::usage)?.unwrap_or(2.0);
    let pose = named_pose(opts.get("pose").unwrap_or("idle"))?;
    let frame = match opts.get("say") {
        Some(text) => {
            let font = Font::load_system()?;
            whisker_render::scene::render(&pose, &Look::orange(), Some(text), Some(&font), scale)?
                .frame
        }
        None => cat::render(&pose, &Look::orange(), scale)
            .ok_or_else(|| io::Error::other("渲染失败"))?,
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
        other => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("未知姿态 {other}，可用：idle blink walk look flip squash"),
            ));
        }
    })
}
