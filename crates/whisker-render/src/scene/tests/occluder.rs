//! 窗口遮挡（隐藏、暗影与中性轮廓晕）与气泡层合成顺序的单元测试。

use super::*;

#[test]
fn occluder_hides_body_keeps_head_and_bubble_intact() {
    let rig = RigPose::from_pose(&Pose::default());
    let occ = whisker_core::geom::Rect::new(0, 0, 112, 288);
    let font = Font::load_system().ok();
    let speech = font.as_ref().map(|_| "探头看看");
    let plain = render_rig_with_onboard_and_occluder(
        &rig,
        &Look::orange(),
        speech,
        None,
        font.as_ref(),
        1.0,
        None,
    )
    .unwrap();
    let clipped = render_rig_with_onboard_and_occluder(
        &rig,
        &Look::orange(),
        speech,
        None,
        font.as_ref(),
        1.0,
        Some(WindowOccluder {
            rect: occ,
            style: OccluderStyle::Hide,
        }),
    )
    .unwrap();
    assert!(plain.frame.is_opaque_at(85, 96 + 108));
    assert!(
        !clipped.frame.is_opaque_at(85, 96 + 108),
        "躯干应被清零透明"
    );
    assert!(clipped.frame.is_opaque_at(134, 96 + 66), "头部应保持不透明");
    let shadowed = render_rig_with_onboard_and_occluder(
        &rig,
        &Look::orange(),
        speech,
        None,
        font.as_ref(),
        1.0,
        Some(WindowOccluder {
            rect: occ,
            style: OccluderStyle::Shadow,
        }),
    )
    .unwrap();
    let body_idx = ((96 + 108) * 192 + 85) * 4;
    let head_idx = ((96 + 66) * 192 + 134) * 4;
    assert!(shadowed.frame.rgba[body_idx + 3] > 0 && shadowed.frame.rgba[body_idx + 3] < 80);
    assert!(shadowed.frame.rgba[body_idx] <= shadowed.frame.rgba[body_idx + 3]);
    assert_eq!(
        &shadowed.frame.rgba[head_idx..head_idx + 4],
        &plain.frame.rgba[head_idx..head_idx + 4],
        "阴影遮挡不应改动露出头部"
    );
    if font.is_some() {
        let top_bytes = 64 * 192 * 4;
        assert_eq!(
            plain.frame.rgba[..top_bytes],
            clipped.frame.rgba[..top_bytes],
            "气泡应在遮挡清零后合成而不被裁切"
        );
        assert_eq!(
            plain.frame.rgba[..top_bytes],
            shadowed.frame.rgba[..top_bytes],
            "气泡应在阴影遮挡后合成而不被变暗"
        );
    }

    // 显式选择 NeutralHalo 阴影样式时，遮挡区切换为中性灰+微亮轮廓，未遮挡头部保持不变。
    let occ_slice = [WindowOccluder {
        rect: occ,
        style: OccluderStyle::Shadow,
    }];
    let halo = render_rig_with_speech_and_shadow(
        &rig,
        &Look::orange(),
        None,
        None,
        None,
        1.0,
        &occ_slice,
        ShadowStyle::NeutralHalo,
    )
    .unwrap();
    assert_ne!(
        &halo.frame.rgba[body_idx..body_idx + 4],
        &shadowed.frame.rgba[body_idx..body_idx + 4]
    );
    assert_eq!(
        &halo.frame.rgba[head_idx..head_idx + 4],
        &plain.frame.rgba[head_idx..head_idx + 4]
    );
}
