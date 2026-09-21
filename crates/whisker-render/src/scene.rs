//! 整窗合成：上面 96 给气泡，下面 192 是猫。窗口的像素就是这里画出来的。

use std::io;

use whisker_core::pose::{CAT_TOP, HEAD_CENTER, Pose, SCENE_SIZE};

use crate::{
    bubble::{self, BubbleStyle},
    canvas::Canvas,
    cat::{self, Look},
    text::Font,
};

/// 气泡留白与最大宽度，逻辑像素。宽度留出两侧，气泡才不会顶到窗口边。
const BUBBLE_MARGIN: f32 = 6.0;
/// 气泡与猫耳朵之间的空隙。
const BUBBLE_GAP: f32 = 4.0;

/// 画好的整窗。
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub frame: crate::frame::Frame,
    /// 气泡尾巴尖的逻辑坐标，没有气泡时是 None。
    pub bubble_tail: Option<(f32, f32)>,
}

/// 画一整窗：猫加上它此刻说的话。没有话就只有猫。
pub fn render(
    pose: &Pose,
    look: &Look,
    speech: Option<&str>,
    font: &Font,
    scale: f32,
) -> io::Result<Scene> {
    let (w, h) = (SCENE_SIZE.0 as u32, SCENE_SIZE.1 as u32);
    let mut cv = Canvas::new(w, h, scale).ok_or_else(|| io::Error::other("窗口尺寸非法"))?;
    let bubble_tail = match speech.filter(|s| !s.trim().is_empty()) {
        Some(text) => {
            let bubble = fit_bubble(text, font, scale)?;
            // 尾巴对着头：朝左时头在窗口的另一半。
            let head_x = if pose.flip {
                SCENE_SIZE.0 - HEAD_CENTER.0
            } else {
                HEAD_CENTER.0
            };
            // 气泡不会比窗口宽，但 clamp 的上下界仍要防着颠倒。
            let max_x = (SCENE_SIZE.0 - bubble.width - BUBBLE_MARGIN).max(BUBBLE_MARGIN);
            let x = (head_x - bubble.width / 2.0).clamp(BUBBLE_MARGIN, max_x);
            let y = CAT_TOP - BUBBLE_GAP - bubble.height;
            cv.paste(&bubble.pixmap, x, y);
            Some((x + bubble.tail.0, y + bubble.tail.1))
        }
        None => None,
    };
    cat::draw_at(&mut cv, pose, look, (0.0, CAT_TOP))
        .ok_or_else(|| io::Error::other("猫没画出来"))?;
    Ok(Scene {
        frame: cv.into_frame(),
        bubble_tail,
    })
}

/// 画好的气泡，带着能直接贴上画布的像素。
struct FittedBubble {
    pixmap: tiny_skia::Pixmap,
    width: f32,
    height: f32,
    tail: (f32, f32),
}

/// 先按正常字号排，气泡高过预留空间就缩一号再排。
fn fit_bubble(text: &str, font: &Font, scale: f32) -> io::Result<FittedBubble> {
    // 文字区宽度要扣掉窗口两侧留白和气泡自己的内边距，气泡整体才塞得进窗口。
    let style = BubbleStyle::default();
    let max_width = SCENE_SIZE.0 - BUBBLE_MARGIN * 2.0 - style.padding * 2.0;
    let budget = CAT_TOP - BUBBLE_GAP - BUBBLE_MARGIN;
    let mut size = 15.0;
    loop {
        let b = bubble::render(text, font, size, max_width, scale, &style)?;
        if b.height <= budget || size <= 11.0 {
            let mut pixmap = tiny_skia::Pixmap::new(b.frame.width, b.frame.height)
                .ok_or_else(|| io::Error::other("气泡尺寸非法"))?;
            pixmap.data_mut().copy_from_slice(&b.frame.rgba);
            return Ok(FittedBubble {
                pixmap,
                width: b.width,
                height: b.height,
                tail: b.tail,
            });
        }
        size -= 1.0;
    }
}
