//! 道具整窗场景预览辅助：猫窝、气泡皮肤、深夜月光柔化、桌面小水碗、呼吸引导光环与番茄钟进度弧。

use std::io;

use whisker_core::{
    pose::{BodyMode, Collar, Emotion, Pose},
    rig::RigPose,
};
use whisker_render::{
    BubbleSkin,
    bubble::{BubbleKind, BubbleStyle, SpeechBubble, render_speech_with_skin},
    canvas::Canvas,
    cat::{self, CozyNestStyle, SunbathGlowStyle, WeatherFxKind, WeatherFxStyle},
    frame::Frame,
    scene,
    text::Font,
};

use crate::cli::Opts;

use super::super::{parse_breed_look, parse_unit};

/// 渲染暖绒猫窝整窗预览（192×288）：后壁在猫身后、前缘软垫与小鱼骨织唛包裹蜷睡小猫底部，可选叠下午后暖阳。
pub(super) fn render_cozy_nest_scene(
    opts: &Opts,
    scale: f32,
    with_sunbeam: bool,
) -> io::Result<Frame> {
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

/// 渲染指定气泡皮肤整窗预览（192×288），`starlight` 可选叠加深夜护眼月光柔化。
pub(super) fn render_bubble_skin_scene(
    opts: &Opts,
    scale: f32,
    skin: BubbleSkin,
    moonlight: bool,
) -> io::Result<Frame> {
    let say = opts.get("say").unwrap_or(match skin {
        BubbleSkin::WarmNote => "记得喝口温水喵~",
        BubbleSkin::Starlight => "夜深了，早点歇息",
        BubbleSkin::Default => "喵~",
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
pub(super) fn render_moonlight_sit_scene(opts: &Opts, scale: f32) -> io::Result<Frame> {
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
pub(super) fn render_water_bowl_lapping_scene(opts: &Opts, scale: f32) -> io::Result<Frame> {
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
pub(super) fn render_moonlight_tint_scene(opts: &Opts, scale: f32) -> io::Result<Frame> {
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

/// 渲染专注呼吸引导柔和光环整窗预览（192×288）：闭目舒缓坐姿小猫背衬薄荷青/柔天蓝同心呼吸光晕。
pub(super) fn render_breathing_inhale_scene(opts: &Opts, scale: f32) -> io::Result<Frame> {
    let progress = match opts.get("t") {
        Some(t) => parse_unit(t, "--t")?,
        None => 0.65,
    };
    let look = parse_breed_look(opts)?;
    let pose = Pose {
        mode: BodyMode::Sit,
        emotion: Emotion::Happy,
        eye_open: 0.14,
        ear_l: -2.0,
        ear_r: -2.0,
        tail_lift: 2.0,
        collar: Collar::FishTag,
        ..Pose::default()
    };
    let rig = RigPose::from_pose(&pose);
    let activity = scene::ExtendedActivityOverlay {
        breathing_aura: Some(scene::BreathingAuraOverlay::new(
            scene::BreathingAuraPhase::Inhale,
            progress,
        )),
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

/// 渲染番茄钟极简进度光环角标整窗预览（192×288）：安静坐姿小猫配右上低干扰暖琥珀进度弧。
pub(super) fn render_focus_ring_scene(opts: &Opts, scale: f32) -> io::Result<Frame> {
    let progress = match opts.get("t") {
        Some(t) => parse_unit(t, "--t")?,
        None => 0.68,
    };
    let look = parse_breed_look(opts)?;
    let pose = Pose {
        mode: BodyMode::Sit,
        collar: Collar::FishTag,
        ..Pose::default()
    };
    let rig = RigPose::from_pose(&pose);
    let activity = scene::ExtendedActivityOverlay {
        focus_ring: Some(scene::FocusRingOverlay::new(
            scene::FocusRingMode::Focus,
            progress,
        )),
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

/// 渲染桌面绿植盛开整窗预览（192×288）：安静坐姿小猫旁摆放盛开猫草盆栽与清透浇水水珠。
pub(super) fn render_desk_plant_blooming_scene(opts: &Opts, scale: f32) -> io::Result<Frame> {
    let phase = match opts.get("t") {
        Some(t) => parse_unit(t, "--t")?,
        None => 0.35,
    };
    let look = parse_breed_look(opts)?;
    let pose = Pose {
        mode: BodyMode::Sit,
        emotion: Emotion::Happy,
        collar: Collar::FishTag,
        ..Pose::default()
    };
    let rig = RigPose::from_pose(&pose);
    let plant = scene::DeskPlantOverlay::new(scene::DeskPlantVisualStage::Blooming, (-54.0, 0.0))
        .with_sway(phase)
        .with_watered_pulse(0.85);
    let activity = scene::ExtendedActivityOverlay {
        desk_plant: Some(plant),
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

/// 渲染今日陪伴高光贴纸卡高清预览（384×416）：圆角暖杏/奶白卡片 + 居中佩戴领结小猫 + 底部脱敏高光徽章。
pub(super) fn render_highlight_card_scene(opts: &Opts) -> io::Result<Frame> {
    let look = parse_breed_look(opts)?;
    let pose = Pose {
        mode: BodyMode::Sit,
        emotion: Emotion::Happy,
        collar: Collar::FishTag,
        ..Pose::default()
    };
    let rig = RigPose::from_pose(&pose);
    let data = scene::HighlightCardData {
        title: opts
            .get("name")
            .map(|n| format!("{n} · 今日陪伴"))
            .unwrap_or_else(|| "团子 · 今日陪伴".to_string()),
        focus_minutes: 45,
        paw_steps: 1280,
        mood_label: "暖洋洋".to_string(),
    };
    Ok(scene::render_highlight_card(
        &rig,
        &look,
        whisker_render::AccessoryKind::Bowtie,
        &data,
    ))
}
