//! 自适应穿窗阴影配色（`ShadowTone`）与着色剪影合成测试。

use whisker_core::{
    behavior::{OccluderStyle, WindowOccluder},
    geom::Rect,
    pose::Pose,
    rig::RigPose,
};

use super::{
    OccluderPass, SHADOW_OCCLUDER_ALPHA, ShadowTone, render_rig_with_onboard_and_occluder_pass,
};
use crate::cat::Look;

#[test]
fn shadow_tone_switches_with_hysteresis_and_handles_nan() {
    let dark_bg = ShadowTone::for_background_luma(0.0, false);
    assert!(dark_bg.is_light, "纯黑背景应切换为亮影");
    assert_eq!(dark_bg.rgb, ShadowTone::LIGHT_RGB);
    assert!(dark_bg.alpha >= SHADOW_OCCLUDER_ALPHA);

    let bright_bg = ShadowTone::for_background_luma(0.95, true);
    assert!(!bright_bg.is_light, "纯白背景应切换回暗影");
    assert_eq!(bright_bg.rgb, ShadowTone::DARK_RGB);

    // 滞回区间 0.42..=0.52 内保持上一状态，避免跨灰底抖动。
    assert!(!ShadowTone::for_background_luma(0.47, false).is_light);
    assert!(ShadowTone::for_background_luma(0.47, true).is_light);

    // 中灰背景对比度较小时应提升透明度，且不超过上限 0.42。
    let mid = ShadowTone::for_background_luma(0.45, false);
    assert!(mid.alpha > SHADOW_OCCLUDER_ALPHA);
    assert!(mid.alpha <= 0.42 + 1e-6);

    assert_eq!(
        ShadowTone::for_background_luma(f32::NAN, true),
        ShadowTone::default_dark()
    );
}

#[test]
fn light_shadow_pass_brightens_occluded_body_and_keeps_premultiplied() {
    let rig = RigPose::from_pose(&Pose::default());
    let look = Look::default();
    let occ = [WindowOccluder {
        rect: Rect::new(0, 96, 192, 192),
        style: OccluderStyle::Shadow,
    }];
    let dark = render_rig_with_onboard_and_occluder_pass(
        &rig,
        &look,
        None,
        None,
        None,
        1.0,
        OccluderPass {
            occluders: &occ,
            shadow_tone: ShadowTone::default_dark(),
        },
    )
    .unwrap();
    let light_tone = ShadowTone::for_background_luma(0.05, false);
    let light = render_rig_with_onboard_and_occluder_pass(
        &rig,
        &look,
        None,
        None,
        None,
        1.0,
        OccluderPass {
            occluders: &occ,
            shadow_tone: light_tone,
        },
    )
    .unwrap();
    // 找一个猫身核心像素确认亮影通道值明显高于暗影且保持预乘不变量。
    let mut found = false;
    for chunk in dark
        .frame
        .rgba
        .chunks_exact(4)
        .zip(light.frame.rgba.chunks_exact(4))
    {
        let (d, l) = chunk;
        assert!(l[0] <= l[3] && l[1] <= l[3] && l[2] <= l[3]);
        if d[3] >= 40 && l[3] >= 40 && l[0] > d[0] + 20 {
            found = true;
            break;
        }
    }
    assert!(found, "亮影剪影在猫身不透明像素处应明显亮于暗影");
}
