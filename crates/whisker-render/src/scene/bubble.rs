//! 整窗合成中的气泡排版、字号自适应、顶边定位与画布贴片辅助函数。

use std::io;

use whisker_core::{
    onboard::OnboardVisual,
    pose::{CAT_TOP, SCENE_SIZE},
    rig::RigPose,
};

use crate::{
    bubble::{self, BubbleHit, BubbleKind, BubbleRect, BubbleSkin, BubbleStyle, SpeechBubble},
    canvas::Canvas,
    text::Font,
};

/// 气泡留白与最大宽度，逻辑像素。宽度留出两侧，气泡才不会顶到窗口边。
pub(super) const BUBBLE_MARGIN: f32 = 6.0;
/// 气泡与猫耳朵之间的空隙。
const BUBBLE_GAP: f32 = 4.0;

/// 气泡贴片后的命中与尾尖元数据。
pub(super) struct PlacedBubble {
    pub tail: Option<(f32, f32)>,
    pub rect: Option<BubbleRect>,
    pub actions: Vec<BubbleHit>,
}

/// 按当前骨骼、开箱状态与气泡微边框皮肤排版并将发言气泡贴上画布。
pub(super) fn place_bubble(
    cv: &mut Canvas,
    rig: &RigPose,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    skin: BubbleSkin,
) -> io::Result<PlacedBubble> {
    // 第三幕鱼形铭牌占着气泡区，只有出错提示或确认话术才叠加气泡，避免把铭牌盖住。
    let suppress_hint = onboard
        .and_then(|ob| ob.tag.as_ref())
        .is_some_and(|tag| tag.dimmed && speech.is_some_and(|s| s.text == "点铭牌开始刻"));
    let (mut tail, mut rect, mut actions) = (None, None, Vec::new());
    if !suppress_hint
        && let Some((msg, font)) = speech.filter(|s| !s.text.trim().is_empty()).zip(font)
    {
        let bubble = fit_bubble(msg, font, scale, skin)?;
        let head_x = rig.head_in_canvas().0;
        let max_x = (SCENE_SIZE.0 - bubble.width - BUBBLE_MARGIN).max(BUBBLE_MARGIN);
        let x = (head_x - bubble.width / 2.0).clamp(BUBBLE_MARGIN, max_x);
        let y = bubble_top(bubble.height);
        cv.paste(&bubble.pixmap, x, y);
        tail = Some((x + bubble.tail.0, y + bubble.tail.1));
        rect = Some(BubbleRect::new(x, y, bubble.width, bubble.body_height));
        actions = bubble
            .actions
            .into_iter()
            .map(|hit| BubbleHit {
                action: hit.action,
                rect: hit.rect.translated(x, y),
            })
            .collect();
    }
    Ok(PlacedBubble {
        tail,
        rect,
        actions,
    })
}

/// 气泡顶边的纵坐标。排得下就与猫耳朵之间留一道缝；最矮字号还排不下就贴着窗口顶，
/// 宁可盖住猫，也不能让开头几行被窗口上边裁掉。
pub(super) fn bubble_top(height: f32) -> f32 {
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
fn fit_bubble(
    msg: SpeechBubble<'_>,
    font: &Font,
    scale: f32,
    skin: BubbleSkin,
) -> io::Result<FittedBubble> {
    // 文字区宽度要扣掉窗口两侧留白和气泡自己的内边距，气泡整体才塞得进窗口。
    let style = BubbleStyle::default();
    let max_width = SCENE_SIZE.0 - BUBBLE_MARGIN * 2.0 - style.padding * 2.0;
    let budget = CAT_TOP - BUBBLE_GAP - BUBBLE_MARGIN;
    let size = bubble::fit_font_size(msg.text, font, max_width, budget, &style, msg.kind);
    let max_h = (msg.kind == BubbleKind::AckRequired).then_some(SCENE_SIZE.1);
    let b = bubble::render_speech_bounded_with_skin(
        msg, font, size, max_width, scale, &style, max_h, skin,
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
