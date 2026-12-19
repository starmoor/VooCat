//! 整窗合成的序列帧替换叠加层与窗口局部遮挡（隐藏、暗影）应用辅助。

use whisker_core::{
    behavior::{OccluderStyle, WindowOccluder},
    pose::{CAT_TOP, SCENE_SIZE},
    rig::RigPose,
    terrain::FOOT_Y,
};

use crate::canvas::{Canvas, ShadowStyle};

use super::{SHADOW_NEUTRAL_ALPHA, SHADOW_OCCLUDER_ALPHA, SpriteOverlay};

/// 若提供了序列帧叠加参数且命中当前行为键，则贴到画布并返回 `true`；否则由调用方回落矢量骨架。
pub(super) fn try_draw_sprite(
    cv: &mut Canvas,
    rig: &RigPose,
    sprite: Option<SpriteOverlay<'_>>,
) -> bool {
    let Some(ov) = sprite else {
        return false;
    };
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
    ) && let Some(size_px) = tiny_skia::IntSize::from_wh(cat_frame.width, cat_frame.height)
        && let Some(pixmap) = tiny_skia::Pixmap::from_vec(cat_frame.rgba, size_px)
    {
        cv.paste(&pixmap, 0.0, CAT_TOP);
        return true;
    }
    false
}

/// 在画完猫、贴气泡前一次性应用所有窗口局部遮挡矩形（阴影按并集计算）。
pub(super) fn apply_occluders(
    cv: &mut Canvas,
    occluders: &[WindowOccluder],
    shadow_style: ShadowStyle,
) {
    if occluders.is_empty() {
        return;
    }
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
