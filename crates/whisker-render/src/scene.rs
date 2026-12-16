//! 整窗合成：上面 96 给气泡，下面 192 是猫。窗口的像素就是这里画出来的。

use std::io;

use whisker_core::{
    behavior::{OccluderStyle, WindowOccluder},
    onboard::OnboardVisual,
    pose::{CAT_TOP, Pose, SCENE_SIZE},
    rig::RigPose,
    stage_prop::PropLayer,
    terrain::FOOT_Y,
};

use crate::{
    bubble::{self, BubbleHit, BubbleKind, BubbleRect, BubbleStyle, SpeechBubble},
    canvas::Canvas,
    cat::{self, Look},
    stage_prop,
    text::Font,
};

/// 气泡留白与最大宽度，逻辑像素。宽度留出两侧，气泡才不会顶到窗口边。
const BUBBLE_MARGIN: f32 = 6.0;
/// 气泡与猫耳朵之间的空隙。
const BUBBLE_GAP: f32 = 4.0;
/// 窗后阴影穿行模式下的默认轮廓透明度倍率（约 24%，模拟窗帘后淡影）。
pub const SHADOW_OCCLUDER_ALPHA: f32 = 0.24;
/// 窗后阴影「深体浅边」样式（`ShadowStyle::NeutralHalo`）的主体默认透明度倍率。
pub const SHADOW_NEUTRAL_ALPHA: f32 = 0.26;

pub use crate::canvas::ShadowStyle;

/// 运行时序列帧形象包叠加参数（命中行为键时替代矢量猫体绘制，未命中时回落矢量骨架）。
#[derive(Debug, Clone, Copy)]
pub struct SpriteOverlay<'a> {
    pub pack: &'a crate::sprite_pack::SpritePack,
    pub behavior_key: &'a str,
    pub phase: f32,
}

/// 画好的整窗。
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub frame: crate::frame::Frame,
    /// 气泡尾巴尖的逻辑坐标，没有气泡时是 None。
    pub bubble_tail: Option<(f32, f32)>,
    /// 气泡主体在 `192×288` 逻辑画布内的命中矩形（不含向下尾巴），没有气泡时是 None。
    pub bubble_rect: Option<BubbleRect>,
    /// 气泡内可点击动作按钮在 `192×288` 逻辑画布内的命中矩形列表。
    pub bubble_actions: Vec<BubbleHit>,
}

/// 画一整窗：猫加上它此刻说的话。没有话或没有字体就只有猫，窗口的大小不变。
/// 运行时的每一帧都从这里出，所以窗口始终是整窗那么大，说话时猫不会上下跳。
pub fn render(
    pose: &Pose,
    look: &Look,
    speech: Option<&str>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    render_with_onboard(pose, look, speech, None, font, scale)
}

/// 画一整窗，并叠加首次开箱道具（包裹、鱼形铭牌、天线星芒与信号波纹）。
pub fn render_with_onboard(
    pose: &Pose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    let rig = RigPose::from_pose(pose);
    render_rig_with_onboard(&rig, look, speech, onboard, font, scale)
}

/// 按连续骨骼姿态画一整窗。
pub fn render_rig(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    render_rig_with_onboard(rig, look, speech, None, font, scale)
}

/// 按连续骨骼姿态画一整窗，并叠加首次开箱道具（包裹、鱼形铭牌、天线星芒与信号波纹）。
pub fn render_rig_with_onboard(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    render_rig_with_onboard_and_occluder(rig, look, speech, onboard, font, scale, None)
}

/// 按连续骨骼姿态画一整窗，并在画完猫、贴气泡前按窗口局部遮挡矩形清零或淡化被遮挡躯干。
pub fn render_rig_with_onboard_and_occluder(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluder: Option<WindowOccluder>,
) -> io::Result<Scene> {
    let slice = occluder.as_slice();
    render_rig_with_onboard_and_occluders(rig, look, speech, onboard, font, scale, slice)
}

/// 按连续骨骼姿态画一整窗，并在画完猫、贴气泡前一次性应用多个窗口局部遮挡矩形（阴影按并集计算）。
pub fn render_rig_with_onboard_and_occluders(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
) -> io::Result<Scene> {
    let bubble = speech.map(|text| SpeechBubble::new(text, BubbleKind::Passive));
    render_rig_with_speech(rig, look, bubble, onboard, font, scale, occluders)
}

/// 按连续骨骼姿态画一整窗，并指定发言气泡交互档位（不含开箱道具）。
pub fn render_rig_with_bubble_kind(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    kind: BubbleKind,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    let bubble = speech.map(|text| SpeechBubble::new(text, kind));
    render_rig_with_speech(rig, look, bubble, None, font, scale, &[])
}

/// 按连续骨骼姿态画一整窗，支持指定三档发言气泡、开箱道具与多个窗口局部遮挡矩形。
pub fn render_rig_with_speech(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
) -> io::Result<Scene> {
    render_rig_with_speech_and_shadow(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        ShadowStyle::Dark,
    )
}

/// 按连续骨骼姿态画一整窗，并允许显式选择窗后阴影样式（`ShadowStyle::Dark` / `NeutralHalo`）。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_speech_and_shadow(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
) -> io::Result<Scene> {
    render_rig_with_sprite(
        rig,
        look,
        speech,
        onboard,
        font,
        scale,
        occluders,
        shadow_style,
        None,
    )
}

/// 按连续骨骼姿态画一整窗，支持可选 `SpriteOverlay` 序列帧替换（未命中行为键时 100% 回落矢量骨架）。
#[allow(clippy::too_many_arguments)]
pub fn render_rig_with_sprite(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
    sprite: Option<SpriteOverlay<'_>>,
) -> io::Result<Scene> {
    let rig = cat::finite_rig(*rig);
    let rig = &rig;
    let (w, h) = (SCENE_SIZE.0 as u32, SCENE_SIZE.1 as u32);
    let mut cv = Canvas::new(w, h, scale).ok_or_else(|| io::Error::other("窗口尺寸非法"))?;
    if let Some(ob) = onboard {
        stage_prop::draw_onboard_layer(&mut cv, look, rig, ob, font, PropLayer::BehindCat);
    }

    let show_cat = onboard.is_none_or(|ob| ob.show_cat);
    if show_cat {
        let mut drew_sprite = false;
        if let Some(ov) = sprite {
            let dpi = cv.scale();
            let cat_w = cv.pixel_size().0;
            let cat_h = ((SCENE_SIZE.1 - CAT_TOP) * dpi).round().max(1.0) as u32;
            let mut cat_frame = crate::frame::Frame::empty(cat_w, cat_h);
            let baseline_y = (FOOT_Y - CAT_TOP).max(1.0);
            if ov.pack.blit_onto_scaled(
                ov.behavior_key,
                ov.phase,
                rig.facing_scale < 0.0,
                dpi,
                baseline_y,
                &mut cat_frame,
            ) && let Some(size_px) =
                tiny_skia::IntSize::from_wh(cat_frame.width, cat_frame.height)
                && let Some(pixmap) = tiny_skia::Pixmap::from_vec(cat_frame.rgba, size_px)
            {
                cv.paste(&pixmap, 0.0, CAT_TOP);
                drew_sprite = true;
            }
        }
        if !drew_sprite {
            cat::draw_rig_at(&mut cv, rig, look, (0.0, CAT_TOP))
                .ok_or_else(|| io::Error::other("猫没画出来"))?;
        }
    }
    if !occluders.is_empty() {
        let mut shadows = Vec::new();
        for occ in occluders {
            match occ.style {
                OccluderStyle::Hide => {
                    cv.clear_pixel_rect(occ.rect.x, occ.rect.y, occ.rect.w, occ.rect.h);
                }
                OccluderStyle::Shadow => {
                    shadows.push((occ.rect.x, occ.rect.y, occ.rect.w, occ.rect.h));
                }
            }
        }
        if !shadows.is_empty() {
            let alpha = match shadow_style {
                ShadowStyle::Dark => SHADOW_OCCLUDER_ALPHA,
                ShadowStyle::NeutralHalo => SHADOW_NEUTRAL_ALPHA,
            };
            let dpi = cv.scale();
            cv.shadow_pixel_rects_with_style_and_scale(&shadows, alpha, shadow_style, dpi);
        }
    }

    if let Some(ob) = onboard {
        stage_prop::draw_onboard_layer(&mut cv, look, rig, ob, font, PropLayer::InFrontOfCat);
    }

    // 第三幕鱼形铭牌占着气泡区，只有出错提示或确认话术才叠加气泡，避免把铭牌盖住。
    let suppress_hint = onboard
        .and_then(|ob| ob.tag.as_ref())
        .is_some_and(|tag| tag.dimmed && speech.is_some_and(|s| s.text == "点铭牌开始刻"));
    let (mut bubble_tail, mut bubble_rect, mut bubble_actions) = (None, None, Vec::new());
    if !suppress_hint
        && let Some((msg, font)) = speech.filter(|s| !s.text.trim().is_empty()).zip(font)
    {
        let bubble = fit_bubble(msg, font, scale)?;
        let head_x = rig.head_in_canvas().0;
        let max_x = (SCENE_SIZE.0 - bubble.width - BUBBLE_MARGIN).max(BUBBLE_MARGIN);
        let x = (head_x - bubble.width / 2.0).clamp(BUBBLE_MARGIN, max_x);
        let y = bubble_top(bubble.height);
        cv.paste(&bubble.pixmap, x, y);
        bubble_tail = Some((x + bubble.tail.0, y + bubble.tail.1));
        bubble_rect = Some(BubbleRect::new(x, y, bubble.width, bubble.body_height));
        bubble_actions = bubble
            .actions
            .into_iter()
            .map(|hit| BubbleHit {
                action: hit.action,
                rect: hit.rect.translated(x, y),
            })
            .collect();
    }
    Ok(Scene {
        frame: cv.into_frame(),
        bubble_tail,
        bubble_rect,
        bubble_actions,
    })
}

/// 气泡顶边的纵坐标。排得下就与猫耳朵之间留一道缝；最矮字号还排不下就贴着窗口顶，
/// 宁可盖住猫，也不能让开头几行被窗口上边裁掉。
fn bubble_top(height: f32) -> f32 {
    (CAT_TOP - BUBBLE_GAP - height).max(0.0)
}

/// 画好的气泡，带着能直接贴上画布的像素与动作命中区。
struct FittedBubble {
    pixmap: tiny_skia::Pixmap,
    width: f32,
    height: f32,
    body_height: f32,
    tail: (f32, f32),
    actions: Vec<BubbleHit>,
}

/// 先按正常字号排，气泡高过预留空间就缩一号再排。
fn fit_bubble(msg: SpeechBubble<'_>, font: &Font, scale: f32) -> io::Result<FittedBubble> {
    // 文字区宽度要扣掉窗口两侧留白和气泡自己的内边距，气泡整体才塞得进窗口。
    let style = BubbleStyle::default();
    let max_width = SCENE_SIZE.0 - BUBBLE_MARGIN * 2.0 - style.padding * 2.0;
    let budget = CAT_TOP - BUBBLE_GAP - BUBBLE_MARGIN;
    let size = bubble::fit_font_size(msg.text, font, max_width, budget, &style, msg.kind);
    let max_h = (msg.kind == bubble::BubbleKind::AckRequired).then_some(SCENE_SIZE.1);
    let b = bubble::render_with_kind_bounded(
        msg.text, font, size, max_width, scale, &style, msg.kind, max_h,
    )?;
    let size_px = tiny_skia::IntSize::from_wh(b.frame.width, b.frame.height)
        .ok_or_else(|| io::Error::other("气泡尺寸非法"))?;
    let pixmap = tiny_skia::Pixmap::from_vec(b.frame.rgba, size_px)
        .ok_or_else(|| io::Error::other("气泡尺寸非法"))?;
    Ok(FittedBubble {
        pixmap,
        width: b.width,
        height: b.height,
        body_height: b.body_height,
        tail: b.tail,
        actions: b.actions,
    })
}

#[cfg(test)]
mod tests;
