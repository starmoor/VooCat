//! 透明 PNG 萌态贴纸高清渲染器（ID-55）：以 2× 默认清晰度（384×384）、纯透明背景、柔和落地影与零气泡输出可直接分享的贴纸帧。

use std::io;

use tiny_skia::Transform;
use whisker_core::rig::RigPose;

use crate::{
    canvas::{self, Canvas},
    cat::{self, CANVAS, Look, rgba},
    frame::Frame,
};

/// 透明贴纸默认清晰度倍率（`192 × 2 = 384×384` 高清透明 PNG）。
pub const DEFAULT_STICKER_SCALE: f32 = 2.0;
/// 贴纸渲染允许的最大倍率，避免异常参数触发超大内存分配。
const MAX_STICKER_SCALE: f32 = 4.0;

/// 渲染透明背景高清萌态贴纸帧（仅含柔和落地影、猫体与当前互动舞台道具，不含发言气泡）。
///
/// 当 `scale` 为非有限值或 `<= 0.0` 时自动回落到 `2.0`（输出 `384×384`）。
pub fn render_transparent_sticker(rig: &RigPose, look: &Look, scale: f32) -> io::Result<Frame> {
    let safe_scale = if scale.is_finite() && scale > 0.0 {
        scale.clamp(1.0, MAX_STICKER_SCALE)
    } else {
        DEFAULT_STICKER_SCALE
    };
    let rig = cat::finite_rig(*rig);
    let mut cv = Canvas::new(CANVAS, CANVAS, safe_scale)
        .ok_or_else(|| io::Error::other("贴纸画布尺寸非法"))?;

    // 柔和椭圆落地接触影（让透明贴纸贴在浅色/深色聊天背景上都有轻盈立体感）
    let body_scale = rig.physique.body_scale.clamp(0.70, 1.25);
    let rx = 46.0 * body_scale;
    let ry = 8.5 * body_scale;
    let cx = CANVAS as f32 * 0.5 + rig.pelvis[0] * 0.06;
    let cy = 152.0;
    if let Some(shadow) = canvas::oval(cx - rx, cy - ry, cx + rx, cy + ry) {
        cv.fill(&shadow, rgba(0x2A_20_1A, 42), Transform::identity());
    }

    cat::draw_rig_at(&mut cv, &rig, look, (0.0, 0.0))
        .ok_or_else(|| io::Error::other("透明贴纸猫体绘制失败"))?;

    Ok(cv.into_frame())
}

#[cfg(test)]
mod tests {
    use super::*;
    use whisker_core::pose::{BodyMode, Emotion, Pose};
    use whisker_core::stage_prop::{PropKind, sample_interactive_prop};

    #[test]
    fn transparent_sticker_renders_2x_hd_unclipped_with_transparent_corners() {
        let rig = RigPose::from_pose(&Pose {
            mode: BodyMode::Sit,
            emotion: Emotion::Happy,
            ..Pose::default()
        });
        let frame = render_transparent_sticker(&rig, &Look::orange(), DEFAULT_STICKER_SCALE)
            .expect("应成功渲染 2x 透明贴纸");
        assert_eq!((frame.width, frame.height), (384, 384));
        let diag = frame.diagnostics();
        assert!(!diag.empty, "贴纸帧不应为空");
        assert!(!diag.is_clipped, "贴纸帧不应裁切画布边缘");
        // 四角应完全透明，确保无背景底色残留
        for (x, y) in [(0, 0), (383, 0), (0, 383), (383, 383)] {
            assert!(!frame.is_opaque_at(x, y), "角点 ({x},{y}) 应为全透明");
        }
    }

    #[test]
    fn transparent_sticker_falls_back_on_invalid_scale_and_supports_props() {
        let (pose, _) = sample_interactive_prop(PropKind::TreatFish, 0.45);
        let rig = RigPose::from_pose(&pose);
        assert!(rig.stage_prop.is_some(), "小鱼干互动姿态应携带舞台道具");

        let fallback = render_transparent_sticker(&rig, &Look::orange(), f32::NAN)
            .expect("非有限倍率应安全回落到 2x");
        assert_eq!((fallback.width, fallback.height), (384, 384));
        let diag = fallback.diagnostics();
        assert!(!diag.empty && !diag.is_clipped, "带道具贴纸应可见且零裁切");
    }
}
