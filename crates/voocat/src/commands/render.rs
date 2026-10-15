//! render：headless 把猫画成 PNG。不建窗口，SSH 会话里也能验渲染结果。

use std::{io, path::PathBuf};

use serde_json::{Value, json};
use whisker_core::paths::display_path;
use whisker_core::pose::{CAT_TOP, Pose};
use whisker_render::{
    canvas::Canvas,
    cat::{self, Look},
    frame::{Frame, FrameDiagnostics},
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
    let (frame, bubble_overlap) = match opts.get("prop") {
        Some(prop) => (render_prop(opts, prop, scale)?, None),
        None => match opts.get("say") {
            Some(text) => {
                let font = Font::load_system()?;
                let scene = whisker_render::scene::render(
                    &named_pose(opts.get("pose").unwrap_or("idle"))?,
                    &Look::orange(),
                    Some(text),
                    Some(&font),
                    scale,
                )?;
                (scene.frame, Some(bubble_overlaps_cat(scene.bubble_tail)))
            }
            None => (
                cat::render(
                    &named_pose(opts.get("pose").unwrap_or("idle"))?,
                    &Look::orange(),
                    scale,
                )
                .ok_or_else(|| io::Error::other("渲染失败"))?,
                None,
            ),
        },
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
        "sit" => Pose {
            mode: whisker_core::pose::BodyMode::Sit,
            ..Pose::default()
        },
        "lie" => Pose {
            mode: whisker_core::pose::BodyMode::Lie,
            ..Pose::default()
        },
        "call" => Pose {
            mode: whisker_core::pose::BodyMode::Sit,
            hind_antenna: 0.96,
            paw_spread: 0.85,
            head_dip: 0.88,
            tongue_out: 0.85,
            lick_phase: 1.4,
            eye_open: 0.68,
            gaze_x: -0.88,
            gaze_y: 0.88,
            ear_l: -14.0,
            ear_r: -8.5,
            fur_puff: 0.35,
            ..Pose::default()
        },
        "calling" => Pose {
            mode: whisker_core::pose::BodyMode::Sit,
            hind_antenna: 1.0,
            paw_spread: 1.0,
            head_dip: 0.92,
            tongue_out: 0.95,
            lick_phase: 1.8,
            eye_open: 0.0,
            gaze_x: -0.85,
            gaze_y: 0.85,
            ear_l: 14.0,
            ear_r: 11.5,
            fur_puff: 0.4,
            ..Pose::default()
        },
        "stretch" => Pose {
            mode: whisker_core::pose::BodyMode::Stand,
            spine_arch: -0.68,
            body_tilt: 13.0,
            body_squash: 1.24,
            body_dy: 7.0,
            head_dx: 5.0,
            head_dy: 12.0,
            head_tilt: -8.0,
            leg_dx: [11.5, 11.0, -3.0, -3.0],
            tail_lift: 18.0,
            tail_wag: 22.0,
            eye_open: 0.22,
            paw_spread: 1.0,
            fur_puff: 0.3,
            ..Pose::default()
        },
        "pounce" => Pose {
            mode: whisker_core::pose::BodyMode::Stand,
            body_squash: 1.20,
            body_dy: -14.0,
            spine_arch: -0.22,
            body_tilt: -8.0,
            head_dx: 5.0,
            head_dy: -3.0,
            head_tilt: -5.0,
            ear_l: -12.0,
            ear_r: -10.0,
            leg_dx: [11.5, 10.5, -9.0, -8.5],
            leg_lift: [10.0, 9.0, 5.0, 4.5],
            tail_lift: 14.0,
            tail_wag: 18.0,
            eye_open: 1.0,
            pupil_scale: 1.35,
            fur_puff: 0.55,
            paw_spread: 0.9,
            ..Pose::default()
        },
        "drag" => Pose {
            mode: whisker_core::pose::BodyMode::Stand,
            dangle: 1.0,
            spine_arch: -0.18,
            body_squash: 1.06,
            head_dy: -2.0,
            eye_open: 1.0,
            ear_l: -14.0,
            ear_r: -14.0,
            paw_spread: 0.55,
            pupil_scale: 1.22,
            ..Pose::default()
        },
        "chase" => Pose {
            mode: whisker_core::pose::BodyMode::Stand,
            spine_arch: -0.22,
            body_tilt: 9.5,
            body_squash: 1.14,
            body_dy: -6.0,
            head_dx: 4.5,
            head_dy: 2.0,
            head_tilt: -4.0,
            ear_l: -14.0,
            ear_r: -10.0,
            leg_dx: [10.5, 8.5, -10.0, -8.0],
            leg_lift: [7.5, 5.5, 6.5, 4.5],
            tail_lift: -4.0,
            tail_wag: 26.0,
            eye_open: 1.0,
            pupil_scale: 1.32,
            fur_puff: 0.28,
            paw_spread: 0.55,
            ..Pose::default()
        },
        "type" => Pose {
            mode: whisker_core::pose::BodyMode::Sit,
            prop: whisker_core::pose::Prop::Keyboard,
            spine_arch: 0.12,
            body_tilt: 4.5,
            head_dy: 3.0,
            head_tilt: 3.0,
            gaze_x: 0.0,
            gaze_y: 0.58,
            paw_lift: [5.0, 0.5],
            tail_wag: 8.0,
            collar: whisker_core::pose::Collar::FishTag,
            ..Pose::default()
        },
        "panic" => Pose {
            mode: whisker_core::pose::BodyMode::Stand,
            emotion: whisker_core::pose::Emotion::Panic,
            fur_puff: 1.0,
            spine_arch: 0.85,
            body_dy: -10.0,
            ear_l: -26.0,
            ear_r: -26.0,
            eye_open: 1.0,
            pupil_scale: 0.30,
            paw_spread: 1.0,
            tail_lift: 30.0,
            ground_alpha: 0.8,
            ..Pose::default()
        },
        "panic-run" => Pose {
            mode: whisker_core::pose::BodyMode::Stand,
            emotion: whisker_core::pose::Emotion::Panic,
            fur_puff: 1.0,
            panic_run: 1.0,
            spine_arch: 0.65,
            body_tilt: 14.0,
            body_dy: -6.0,
            body_squash: 1.12,
            leg_dx: [12.0, -12.0, -11.5, 11.5],
            leg_lift: [9.0, 0.0, 0.0, 8.0],
            ear_l: -28.0,
            ear_r: -24.0,
            eye_open: 1.0,
            pupil_scale: 0.32,
            paw_spread: 1.0,
            tail_lift: 24.0,
            ground_alpha: 0.75,
            landing_dust: 0.65,
            ..Pose::default()
        },
        "landing" => Pose {
            mode: whisker_core::pose::BodyMode::Stand,
            body_squash: 0.82,
            body_dy: 4.0,
            ground_alpha: 1.0,
            landing_dust: 0.85,
            collar: whisker_core::pose::Collar::FishTag,
            ..Pose::default()
        },
        "landing-window" => Pose {
            mode: whisker_core::pose::BodyMode::Stand,
            body_squash: 0.88,
            body_dy: 2.5,
            ground_alpha: 0.78,
            landing_dust: 0.0,
            landing_surface: whisker_core::pose::LandingSurface::Window,
            collar: whisker_core::pose::Collar::FishTag,
            ..Pose::default()
        },
        "collar" => Pose {
            mode: whisker_core::pose::BodyMode::Sit,
            emotion: whisker_core::pose::Emotion::Happy,
            collar: whisker_core::pose::Collar::FishTag,
            blush: 0.85,
            ..Pose::default()
        },
        "held" => Pose {
            mode: whisker_core::pose::BodyMode::Stand,
            dangle: 1.0,
            spine_arch: -0.18,
            body_squash: 1.06,
            head_dy: -2.0,
            eye_open: 1.0,
            ear_l: -14.0,
            ear_r: -14.0,
            paw_spread: 0.55,
            pupil_scale: 1.22,
            emotion: whisker_core::pose::Emotion::Curious,
            ..Pose::default()
        },
        "struggle" => {
            // 对齐 `behavior/micro_poses.rs` 中 `ScruffStruggle` 在 `t = 0.30, w = 1.0` 的公式（叠加在 `Held` 上）。
            let t = 0.30_f32;
            let claw = (t * 26.0).sin();
            let kick = (t * 22.0 + 0.9).sin();
            let twist = (t * 14.0).sin();
            Pose {
                mode: whisker_core::pose::BodyMode::Stand,
                dangle: 0.35,
                body_squash: 1.06,
                body_dx: twist * 4.2,
                body_tilt: twist * 10.5,
                spine_arch: 0.25 + 0.18 * twist.abs(),
                head_dy: -2.0,
                head_tilt: -twist * 11.0,
                ear_l: -28.0 + claw * 4.0,
                ear_r: -24.0 - claw * 4.0,
                leg_dx: [
                    5.5 + claw * 6.0,
                    5.5 - claw * 6.0,
                    -3.0 + kick * 7.0,
                    -3.0 - kick * 7.0,
                ],
                leg_lift: [
                    4.5 + claw.max(0.0) * 6.0,
                    4.5 + (-claw).max(0.0) * 6.0,
                    kick.max(0.0) * 5.5,
                    (-kick).max(0.0) * 5.5,
                ],
                paw_spread: 0.92,
                blush: 0.78,
                fur_puff: 0.52,
                tail_lift: 14.0,
                tail_wag: twist * 36.0,
                eye_open: 1.0,
                pupil_scale: 1.22,
                emotion: whisker_core::pose::Emotion::Curious,
                ..Pose::default()
            }
        }
        "groom" => {
            // 对齐 `behavior/poses.rs` 中 `apply_groom(FacePaw)` 在 `t = 0.50, total_s = 5.0` 的公式。
            let t = 0.50_f32;
            let w = (t / 0.45)
                .clamp(0.0, 1.0)
                .min(((5.0 - t) / 0.45).clamp(0.0, 1.0));
            let cycle = (t * std::f32::consts::TAU / 1.4).rem_euclid(std::f32::consts::TAU);
            let lick = (cycle < std::f32::consts::PI) as i32 as f32;
            let wave = cycle.sin().max(0.0);
            let wipe = (cycle - std::f32::consts::PI).sin().max(0.0);
            Pose {
                mode: whisker_core::pose::BodyMode::Sit,
                paw_lift: [(9.5 + 3.0 * wave + 2.5 * wipe) * w, 0.0],
                paw_spread: (0.35 + 0.35 * wave) * w,
                head_dip: (0.28 + 0.18 * wipe) * w,
                head_dx: (2.2 - 1.4 * wipe) * w,
                head_dy: (2.5 + 2.2 * wipe) * w,
                head_tilt: (-8.0 * wave + 11.0 * wipe) * w,
                tongue_out: 0.72 * lick * wave * w,
                lick_phase: cycle,
                spine_arch: 0.14 * w,
                eye_open: 1.0 * (1.0 - w) + (0.32 - 0.12 * wipe) * w,
                ear_l: -8.0 * w,
                ear_r: -6.0 * w,
                tail_wag: (t * 1.8).sin() * 9.0,
                fur_puff: 0.25 * w,
                ..Pose::default()
            }
        }
        "yawn" => Pose {
            mode: whisker_core::pose::BodyMode::Sit,
            emotion: whisker_core::pose::Emotion::Sleepy,
            body_squash: 1.08,
            spine_arch: 0.18,
            head_dy: -3.0,
            head_tilt: -15.0,
            ear_l: -14.0,
            ear_r: -12.0,
            eye_open: 0.08,
            tongue_out: 0.60,
            paw_spread: 0.35,
            tail_lift: 8.0,
            fur_puff: 0.22,
            ..Pose::default()
        },
        other => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "未知姿态 {other}，可用：idle blink walk look flip squash cover peek sit lie call calling stretch pounce drag chase type panic panic-run landing landing-window collar held struggle groom yawn"
                ),
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            v["margins"],
            json!({"left": 1, "top": 2, "right": 0, "bottom": 2})
        );
        assert_eq!(
            v["clipped"],
            json!({"left": false, "top": false, "right": true, "bottom": false})
        );
        assert_eq!(v["is_clipped"], true);
        assert_eq!(v["opaque_pixels"], 2);
        assert_eq!(v["total_pixels"], 80);
        assert_eq!(v["fill_ratio"], 0.025);
        assert_eq!(v["empty"], false);
        assert_eq!(v["bubble_overlap"], true);
        assert!(!bubble_overlaps_cat(Some((96.0, CAT_TOP))));
        assert!(!bubble_overlaps_cat(None));
    }
}
