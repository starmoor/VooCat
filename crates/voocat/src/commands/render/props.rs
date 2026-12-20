//! 道具预览与开箱第三幕铭牌渲染：支持包裹、铭牌刻字/擦除、信号波与整窗铭牌预览。

use std::io;

use whisker_core::pose::Pose;
use whisker_render::{
    canvas::Canvas,
    cat::{
        AmbientFxStyle, AmbientKind, CozyNestStyle, LaserDotStyle, Look, PawprintsStyle,
        PounceDustStyle, ScratchSparksStyle, SunbathGlowStyle, WeatherFxKind, WeatherFxStyle,
        draw_ambient_fx, draw_cozy_nest_back, draw_cozy_nest_front, draw_laser_dot, draw_pawprints,
        draw_pounce_dust, draw_scratch_sparks, draw_sunbath_glow, draw_weather_fx,
    },
    frame::Frame,
    props::{self, Package, Tag},
    scene,
    stage_prop::{RollingYarnStyle, draw_rolling_yarn_ball},
    text::Font,
};

use crate::cli::Opts;

use super::{bad_input, parse_breed_look, parse_frames, parse_unit};

/// 道具预览默认的格数。
const PROP_FRAMES: u32 = 6;
/// 每一格的逻辑边长，与猫的那块画布一致。
const CELL: f32 = 192.0;
/// 预览的道具，帮助文字里也列着这份名单。
const PROPS: &[&str] = &[
    "package",
    "tag",
    "tag-erase",
    "waves",
    "onboard-nameplate",
    "laser-dust",
    "ambient-sleep-zzz",
    "ambient-happy-hearts",
    "ambient-night-moon",
    "ambient-morning-glow",
    "yarn-roll",
    "yarn-roll-bounce",
    "social-cuddle",
    "weather-sunbeam",
    "weather-rain",
    "weather-snow",
    "weather-leaves",
    "sunbath-glow",
    "scratch-sparks",
    "pawprints",
    "cozy-nest",
    "cozy-nest-empty",
    "cozy-nest-sunbeam",
    "bubble-warm-note",
    "bubble-starlight",
    "moonlight-sit",
    "water-bowl-lapping",
    "moonlight-tint",
];

/// 把一个道具在一段动作里的样子并排画出来，用来在 Mac 上看效果。
/// 不给 `--t` 就按 `--frames` 把 0 到 1 均匀切开，给了就只画那一刻。
pub(super) fn render_prop(opts: &Opts, prop: &str, scale: f32) -> io::Result<Frame> {
    if prop == "onboard-nameplate" {
        return render_onboard_nameplate(opts, scale);
    }
    if prop == "social-cuddle" {
        return render_social_cuddle(opts, scale);
    }
    if prop == "cozy-nest" {
        return render_cozy_nest_scene(opts, scale, false);
    }
    if prop == "cozy-nest-sunbeam" {
        return render_cozy_nest_scene(opts, scale, true);
    }
    if prop == "bubble-warm-note" {
        return render_bubble_skin_scene(opts, scale, whisker_render::BubbleSkin::WarmNote, false);
    }
    if prop == "bubble-starlight" {
        return render_bubble_skin_scene(opts, scale, whisker_render::BubbleSkin::Starlight, true);
    }
    if prop == "moonlight-sit" {
        return render_moonlight_sit_scene(opts, scale);
    }
    if prop == "water-bowl-lapping" {
        return render_water_bowl_lapping_scene(opts, scale);
    }
    if prop == "moonlight-tint" {
        return render_moonlight_tint_scene(opts, scale);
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
                        tilt: -(*t * std::f32::consts::PI).sin() * 3.5,
                        erase: *t,
                        ..Tag::default()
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
            "laser-dust" => {
                let p = t.clamp(0.0, 0.92);
                draw_pounce_dust(&mut cv, PounceDustStyle::new((96.0, 142.0), p), (ox, 0.0));
                let head_x = 128.0 + 18.0 * p;
                let head_y = 68.0 - 12.0 * p;
                let tail_x = head_x - 42.0;
                let tail_y = head_y + 24.0;
                draw_laser_dot(
                    &mut cv,
                    LaserDotStyle::new((head_x, head_y)).with_trail((tail_x, tail_y)),
                    (ox, 0.0),
                );
            }
            "ambient-sleep-zzz"
            | "ambient-happy-hearts"
            | "ambient-night-moon"
            | "ambient-morning-glow" => {
                let kind = match prop {
                    "ambient-sleep-zzz" => AmbientKind::SleepZzz,
                    "ambient-happy-hearts" => AmbientKind::HappyHearts,
                    "ambient-night-moon" => AmbientKind::NightMoon,
                    _ => AmbientKind::MorningGlow,
                };
                let style = AmbientFxStyle::new(kind, *t).with_anchor((96.0, 96.0));
                draw_ambient_fx(&mut cv, style, (ox, 0.0));
            }
            "yarn-roll" => {
                let p = t.clamp(0.0, 1.0);
                let cx = 78.0 + 42.0 * p;
                let bounce_wave = (p * std::f32::consts::PI * 2.0).sin();
                let lift = bounce_wave.max(0.0) * 6.0;
                let squash = (-bounce_wave).max(0.0) * 0.42;
                let style =
                    RollingYarnStyle::new((cx, 122.0 - lift), p * std::f32::consts::TAU * 1.4)
                        .with_velocity(0.72)
                        .with_bounce(squash, lift);
                draw_rolling_yarn_ball(&mut cv, &look, style, (ox, 0.0));
            }
            "yarn-roll-bounce" => {
                let p = t.clamp(0.0, 1.0);
                let cx = 96.0 + 28.0 * p;
                let squash = (0.72 - (p - 0.35).abs() * 1.2).clamp(0.25, 0.78);
                let style =
                    RollingYarnStyle::new((cx, 128.0), 1.4 + p * std::f32::consts::TAU * 2.2)
                        .with_velocity(0.95)
                        .with_bounce(squash, 0.0);
                draw_rolling_yarn_ball(&mut cv, &look, style, (ox, 0.0));
            }
            "weather-sunbeam" | "weather-rain" | "weather-snow" | "weather-leaves" => {
                let kind = match prop {
                    "weather-sunbeam" => WeatherFxKind::Sunbeam,
                    "weather-rain" => WeatherFxKind::Rain,
                    "weather-snow" => WeatherFxKind::Snow,
                    _ => WeatherFxKind::Leaves,
                };
                draw_weather_fx(&mut cv, WeatherFxStyle::new(kind, *t), (ox, 0.0));
            }
            "sunbath-glow" => {
                draw_sunbath_glow(&mut cv, SunbathGlowStyle::new(*t), (ox, 0.0));
            }
            "scratch-sparks" => {
                draw_scratch_sparks(&mut cv, ScratchSparksStyle::new(*t), (ox, 0.0));
            }
            "pawprints" => {
                draw_pawprints(&mut cv, PawprintsStyle::new(*t), (ox, 0.0));
            }
            "cozy-nest-empty" => {
                let style = CozyNestStyle::new().with_occupied(false);
                draw_cozy_nest_back(&mut cv, style, (ox, 0.0));
                draw_cozy_nest_front(&mut cv, style, (ox, 0.0));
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

/// 渲染多猫贴贴打盹微表情与柔和暖心氛围粒子整窗预览（192×288）。
fn render_social_cuddle(opts: &Opts, scale: f32) -> io::Result<Frame> {
    use whisker_core::{
        pose::{BodyMode, Collar, Emotion},
        rig::RigPose,
    };
    let phase = match opts.get("t") {
        Some(t) => parse_unit(t, "--t")?,
        None => 0.40,
    };
    let look = parse_breed_look(opts)?;
    let pose = Pose {
        mode: BodyMode::Lie,
        emotion: Emotion::Happy,
        eye_open: 0.14,
        head_dx: -4.0,
        head_dy: 2.0,
        head_tilt: -6.5,
        ear_l: -6.0,
        ear_r: -4.0,
        tail_lift: -4.0,
        tail_wag: 14.0,
        collar: Collar::FishTag,
        ..Pose::default()
    };
    let rig = RigPose::from_pose(&pose);
    let mut ambient_style =
        AmbientFxStyle::new(AmbientKind::HappyHearts, phase).with_anchor((138.0, 32.0));
    ambient_style.intensity = 0.88;
    let sc = scene::render_rig_with_overlays(
        &rig,
        &look,
        None,
        None,
        None,
        scale,
        &[],
        scene::ShadowStyle::Dark,
        None,
        None,
        Some(scene::AmbientOverlay {
            style: ambient_style,
        }),
    )?;
    Ok(sc.frame)
}

/// 渲染暖绒猫窝整窗预览（192×288）：后壁在猫身后、前缘软垫与小鱼骨织唛包裹蜷睡小猫底部，可选叠下午后暖阳。
fn render_cozy_nest_scene(opts: &Opts, scale: f32, with_sunbeam: bool) -> io::Result<Frame> {
    use whisker_core::{
        pose::{BodyMode, Collar, Emotion},
        rig::RigPose,
    };
    let phase = match opts.get("t") {
        Some(t) => parse_unit(t, "--t")?,
        None => 0.35,
    };
    let look = parse_breed_look(opts)?;
    let pose = Pose {
        mode: BodyMode::Lie,
        emotion: Emotion::Happy,
        eye_open: 0.12,
        head_dx: -10.0,
        head_dy: 2.5,
        head_tilt: -5.0,
        ear_l: -5.0,
        ear_r: -4.0,
        tail_lift: -5.0,
        tail_wag: 10.0,
        collar: Collar::FishTag,
        ..Pose::default()
    };
    let rig = RigPose::from_pose(&pose);
    let nest = CozyNestStyle::new().with_occupied(true).with_breath(phase);
    let activity = scene::ExtendedActivityOverlay {
        sunbath: with_sunbeam.then(|| SunbathGlowStyle::new(phase).with_intensity(0.76)),
        cozy_nest: Some(scene::CozyNestOverlay { style: nest }),
        ..scene::ExtendedActivityOverlay::default()
    };
    let weather = with_sunbeam.then(|| scene::WeatherOverlay {
        style: WeatherFxStyle::new(WeatherFxKind::Sunbeam, phase).with_intensity(0.68),
    });
    let sc = scene::render_rig_with_extended_overlays(
        &rig,
        &look,
        None,
        None,
        None,
        scale,
        &[],
        scene::ShadowStyle::Dark,
        None,
        None,
        None,
        None,
        weather,
        Some(activity),
    )?;
    Ok(sc.frame)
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
        ..Tag::default()
    }
}

/// 渲染指定气泡皮肤整窗预览（192×288），`starlight` 可选叠加深夜护眼月光柔化。
fn render_bubble_skin_scene(
    opts: &Opts,
    scale: f32,
    skin: whisker_render::BubbleSkin,
    moonlight: bool,
) -> io::Result<Frame> {
    use whisker_core::pose::{BodyMode, Emotion};
    use whisker_render::bubble::{BubbleKind, BubbleStyle, SpeechBubble, render_speech_with_skin};
    use whisker_render::cat;
    let say = opts.get("say").unwrap_or(match skin {
        whisker_render::BubbleSkin::WarmNote => "记得喝口温水喵~",
        whisker_render::BubbleSkin::Starlight => "夜深了，早点歇息",
        whisker_render::BubbleSkin::Default => "喵~",
    });
    let look = parse_breed_look(opts)?;
    let pose = Pose {
        mode: BodyMode::Sit,
        emotion: Emotion::Happy,
        ..Pose::default()
    };
    let mut cv = Canvas::new(192, 288, scale).ok_or_else(|| io::Error::other("画布尺寸非法"))?;
    cat::draw_at(&mut cv, &pose, &look, (0.0, 96.0))
        .ok_or_else(|| io::Error::other("猫绘制失败"))?;
    let mut frame = cv.into_frame();
    if let Ok(font) = Font::load_system() {
        let bubble = render_speech_with_skin(
            SpeechBubble::new(say, BubbleKind::Passive),
            &font,
            13.0,
            150.0,
            scale,
            &BubbleStyle::default(),
            skin,
        )?;
        let bx = (((192.0 - bubble.width) * 0.5).max(4.0) * scale).round() as i32;
        let by = ((96.0 - bubble.height - 4.0).max(4.0) * scale).round() as i32;
        blit_premul(&mut frame, &bubble.frame, bx, by);
    }
    if moonlight {
        whisker_render::apply_moonlight_tint(&mut frame, 0.55);
    }
    Ok(frame)
}

/// 将预乘 RGBA 的 `src` 帧按 source-over 叠加到 `dst` 的 `(dx, dy)` 物理像素坐标。
fn blit_premul(dst: &mut Frame, src: &Frame, dx: i32, dy: i32) {
    let dw = dst.width as i32;
    let dh = dst.height as i32;
    for sy in 0..src.height as i32 {
        let ty = dy + sy;
        if ty < 0 || ty >= dh {
            continue;
        }
        for sx in 0..src.width as i32 {
            let tx = dx + sx;
            if tx < 0 || tx >= dw {
                continue;
            }
            let si = ((sy as usize) * (src.width as usize) + (sx as usize)) * 4;
            let sa = src.rgba[si + 3] as f32 / 255.0;
            if sa <= 0.0 {
                continue;
            }
            let di = ((ty as usize) * (dst.width as usize) + (tx as usize)) * 4;
            let inv = 1.0 - sa;
            for c in 0..4 {
                let s_ch = src.rgba[si + c] as f32;
                let d_ch = dst.rgba[di + c] as f32;
                dst.rgba[di + c] = (s_ch + d_ch * inv).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// 渲染深夜护眼月光柔化后的坐姿小猫预览（192×192）。
fn render_moonlight_sit_scene(opts: &Opts, scale: f32) -> io::Result<Frame> {
    use whisker_core::pose::{BodyMode, Emotion};
    use whisker_render::cat;
    let look = parse_breed_look(opts)?;
    let pose = Pose {
        mode: BodyMode::Sit,
        emotion: Emotion::Happy,
        ..Pose::default()
    };
    let mut frame = cat::render(&pose, &look, scale).ok_or_else(|| io::Error::other("渲染失败"))?;
    whisker_render::apply_moonlight_tint(&mut frame, 0.65);
    Ok(frame)
}

/// 渲染桌面小水碗舔水整窗预览（192×288）：前倾坐姿小猫配陶瓷水碗、清透涟漪与轻溅水珠。
fn render_water_bowl_lapping_scene(opts: &Opts, scale: f32) -> io::Result<Frame> {
    use whisker_core::{
        pose::{BodyMode, Collar, Emotion},
        rig::RigPose,
    };
    let phase = match opts.get("t") {
        Some(t) => parse_unit(t, "--t")?,
        None => 0.35,
    };
    let look = parse_breed_look(opts)?;
    let pose = Pose {
        mode: BodyMode::Sit,
        emotion: Emotion::Happy,
        eye_open: 0.32,
        head_dx: 8.0,
        head_dy: 10.0,
        head_tilt: 12.0,
        gaze_x: 0.55,
        gaze_y: 0.72,
        ear_l: 2.0,
        ear_r: 3.0,
        tail_lift: 4.0,
        tail_wag: 8.0,
        collar: Collar::FishTag,
        ..Pose::default()
    };
    let rig = RigPose::from_pose(&pose);
    let bowl =
        scene::WaterBowlOverlay::new(scene::WaterBowlVisualPhase::Lapping, (38.0, 0.0), phase);
    let activity = scene::ExtendedActivityOverlay {
        water_bowl: Some(bowl),
        ..scene::ExtendedActivityOverlay::default()
    };
    let sc = scene::render_rig_with_extended_overlays(
        &rig,
        &look,
        None,
        None,
        None,
        scale,
        &[],
        scene::ShadowStyle::Dark,
        None,
        None,
        None,
        None,
        None,
        Some(activity),
    )?;
    Ok(sc.frame)
}

/// 渲染实机管线深夜月光柔化整窗预览（192×288）：直连 `render_rig_with_style` 与星夜微光气泡皮肤。
fn render_moonlight_tint_scene(opts: &Opts, scale: f32) -> io::Result<Frame> {
    use whisker_core::{
        pose::{BodyMode, Collar, Emotion},
        rig::RigPose,
    };
    use whisker_render::bubble::{BubbleKind, BubbleSkin, SpeechBubble};
    let look = parse_breed_look(opts)?;
    let font = Font::load_system().ok();
    let pose = Pose {
        mode: BodyMode::Sit,
        emotion: Emotion::Happy,
        eye_open: 0.28,
        collar: Collar::FishTag,
        ..Pose::default()
    };
    let rig = RigPose::from_pose(&pose);
    let speech = font
        .as_ref()
        .map(|_| SpeechBubble::new("夜深了，早点歇息", BubbleKind::Passive));
    let style = scene::SceneStyle {
        bubble_skin: BubbleSkin::Starlight,
        moonlight_strength: 0.55,
    };
    let sc = scene::render_rig_with_style(
        &rig,
        &look,
        speech,
        None,
        font.as_ref(),
        scale,
        &[],
        scene::ShadowStyle::Dark,
        None,
        None,
        None,
        None,
        None,
        None,
        style,
    )?;
    Ok(sc.frame)
}
