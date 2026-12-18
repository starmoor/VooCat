//! 像素遮罩压暗与 `ShadowStyle::NeutralHalo`（1x/2x DPI 及端到端场景）的单元测试。

use super::*;

#[test]
fn shadow_pixel_rect_tints_only_opaque_pixels_and_keeps_premultiplied() {
    let mut cv = Canvas::new(4, 1, 1.0).unwrap();
    let data = cv.pixmap.data_mut();
    data[0..4].copy_from_slice(&[240, 160, 40, 255]);
    data[4..8].copy_from_slice(&[0, 0, 0, 0]);
    data[8..12].copy_from_slice(&[100, 100, 100, 100]);
    data[12..16].copy_from_slice(&[240, 160, 40, 255]);
    cv.shadow_pixel_rect(0, 0, 3, 1, 0.24);
    let d = cv.pixmap.data();
    let na = d[3];
    assert_eq!(na, 61);
    assert!(d[0] <= na && d[1] <= na && d[2] <= na);
    assert!(d[0] < d[1] && d[1] < d[2], "应偏冷暗色 {:?}", &d[0..4]);
    assert_eq!(&d[4..8], &[0, 0, 0, 0], "透明像素不应被上色");
    assert_eq!(d[11], 24);
    assert_eq!(&d[12..16], &[240, 160, 40, 255], "矩形外像素不应被改动");
    cv.shadow_pixel_rect(0, 0, 1, 1, f32::NAN);
    assert_eq!(cv.pixmap.data()[3], 61);
    let mut overlap = Canvas::new(2, 1, 1.0).unwrap();
    overlap
        .pixmap
        .data_mut()
        .copy_from_slice(&[240, 160, 40, 255, 240, 160, 40, 255]);
    overlap.shadow_pixel_rects(&[(0, 0, 2, 1), (0, 0, 1, 1)], 0.24);
    assert_eq!(overlap.pixmap.data()[3], 61, "重叠矩形不应二次压暗");
    assert_eq!(overlap.pixmap.data()[7], 61);
}

#[test]
fn shadow_style_dark_matches_legacy_and_neutral_halo_contrasts_on_black_and_white() {
    let make_canvas = || {
        let mut cv = Canvas::new(7, 7, 1.0).unwrap();
        let data = cv.pixmap.data_mut();
        // 中间 3×3 实心色块，四周留 2px 透明边以观察 1px 外轮廓。
        for y in 2..=4 {
            for x in 2..=4 {
                let i = (y * 7 + x) * 4;
                data[i..i + 4].copy_from_slice(&[240, 160, 40, 255]);
            }
        }
        cv
    };

    let mut legacy = make_canvas();
    legacy.shadow_pixel_rects(&[(0, 0, 7, 7)], 0.24);
    let mut dark = make_canvas();
    dark.shadow_pixel_rects_with_style(&[(0, 0, 7, 7)], 0.24, ShadowStyle::Dark);
    assert_eq!(
        legacy.into_frame().rgba,
        dark.into_frame().rgba,
        "ShadowStyle::Dark 必须与既有淡暗剪影完全一致"
    );

    let mut halo = make_canvas();
    halo.shadow_pixel_rects_with_style(&[(0, 0, 7, 7)], 0.30, ShadowStyle::NeutralHalo);
    let frame = halo.into_frame();

    // 所有像素均须保持合法预乘（RGB <= A）且无溢出。
    for px in frame.rgba.chunks_exact(4) {
        assert!(
            px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3],
            "非法预乘像素：{px:?}"
        );
    }

    let composite_luma = |px: [u8; 4], bg: f32| -> f32 {
        let inv_a = 1.0 - f32::from(px[3]) / 255.0;
        let r = f32::from(px[0]) + bg * inv_a;
        let g = f32::from(px[1]) + bg * inv_a;
        let b = f32::from(px[2]) + bg * inv_a;
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };

    let center = frame.pixel(3, 3).unwrap();
    let rim = frame.pixel(1, 3).unwrap();
    let far = frame.pixel(0, 0).unwrap();

    // 1px 外轮廓点亮，远端透明像素保持清零。
    assert!(
        rim[3] > 0 && rim[3] <= 110,
        "1px 淡色外轮廓 alpha 异常：{rim:?}"
    );
    assert_eq!(far, [0, 0, 0, 0], "轮廓外透明像素不应被染色");

    // 纯黑底 (#000000) 上：深体浅边方案保持深色躯干与清晰浅色外轮廓。
    let center_on_black = composite_luma(center, 0.0);
    let rim_on_black = composite_luma(rim, 0.0);
    assert!(
        center_on_black < 20.0 && rim_on_black >= 60.0,
        "纯黑底深体浅边对比度异常：center={center_on_black:.1}, rim={rim_on_black:.1}"
    );

    // 纯白底 (#FFFFFF) 上：中性灰躯干具备清晰可辨亮度差，且不会过重突兀。
    let center_on_white = composite_luma(center, 255.0);
    let diff_on_white = 255.0 - center_on_white;
    assert!(
        (25.0..=80.0).contains(&diff_on_white),
        "纯白底对比度应在克制可辨区间：diff={diff_on_white:.1}"
    );
}

#[test]
fn neutral_halo_1x_and_2x_have_dark_body_light_rim_and_differ_from_dark() {
    use whisker_core::{
        behavior::{OccluderStyle, WindowOccluder},
        geom::Rect,
        pose::Pose,
        rig::RigPose,
    };

    let unpremul_luma = |px: [u8; 4]| -> f32 {
        let a = f32::from(px[3]);
        (0.2126 * f32::from(px[0]) + 0.7152 * f32::from(px[1]) + 0.0722 * f32::from(px[2])) * 255.0
            / a
    };
    let classify = |frame: &Frame| -> (usize, usize) {
        let (mut dark_body, mut light_rim) = (0usize, 0usize);
        for chunk in frame.rgba.chunks_exact(4) {
            let px = [chunk[0], chunk[1], chunk[2], chunk[3]];
            assert!(
                px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3],
                "非法预乘像素：{px:?}"
            );
            if px[3] == 0 {
                continue;
            }
            let luma = unpremul_luma(px);
            if luma < 60.0 {
                dark_body += 1;
            } else if luma > 200.0 {
                light_rim += 1;
            }
        }
        (dark_body, light_rim)
    };

    let render_square = |scale: f32, style: ShadowStyle| -> Frame {
        let s = scale as usize;
        let mut cv = Canvas::new(16, 16, scale).unwrap();
        let (pw, ph) = cv.pixel_size();
        let data = cv.pixmap.data_mut();
        for y in (4 * s)..(12 * s) {
            for x in (4 * s)..(12 * s) {
                let i = (y * pw as usize + x) * 4;
                data[i..i + 4].copy_from_slice(&[240, 160, 40, 255]);
            }
        }
        cv.shadow_pixel_rects_with_style(&[(0, 0, pw as i32, ph as i32)], 0.26, style);
        cv.into_frame()
    };

    let (dark_1x, halo_1x) = (
        render_square(1.0, ShadowStyle::Dark),
        render_square(1.0, ShadowStyle::NeutralHalo),
    );
    let (dark_2x, halo_2x) = (
        render_square(2.0, ShadowStyle::Dark),
        render_square(2.0, ShadowStyle::NeutralHalo),
    );
    assert_eq!(classify(&dark_1x).1, 0, "Dark 模式不应产生浅色外轮廓");
    assert_eq!(classify(&dark_2x).1, 0, "Dark 模式 2x 不应产生浅色外轮廓");
    let (body_1x, rim_1x) = classify(&halo_1x);
    let (body_2x, rim_2x) = classify(&halo_2x);
    assert!(
        body_1x == 64 && rim_1x > 0,
        "1x 应同时含深色主体与浅色外轮廓"
    );
    assert!(
        body_2x == 256 && rim_2x > rim_1x * 2,
        "2x DPI 外轮廓应随缩放加粗：rim_1x={rim_1x}, rim_2x={rim_2x}"
    );
    assert!(unpremul_luma(halo_1x.pixel(3, 8).unwrap()) > 200.0);
    assert_eq!(halo_1x.pixel(2, 8).unwrap(), [0, 0, 0, 0]);
    assert!(unpremul_luma(halo_2x.pixel(6, 16).unwrap()) > 200.0);
    assert_eq!(halo_2x.pixel(5, 16).unwrap(), [0, 0, 0, 0]);
    assert_ne!(halo_1x.rgba, dark_1x.rgba);
    assert_ne!(halo_2x.rgba, dark_2x.rgba);

    // 端到端场景路径（经 scene.rs 透传 DPI）：全遮挡下 1x/2x 均存在深体与浅边且与 Dark 明显区分。
    let rig = RigPose::from_pose(&Pose::default());
    let look = crate::cat::Look::orange();
    for scale in [1.0f32, 2.0f32] {
        let occ = [WindowOccluder {
            rect: Rect::new(0, 0, (400.0 * scale) as i32, (400.0 * scale) as i32),
            style: OccluderStyle::Shadow,
        }];
        let d = crate::scene::render_rig_with_speech_and_shadow(
            &rig,
            &look,
            None,
            None,
            None,
            scale,
            &occ,
            ShadowStyle::Dark,
        )
        .unwrap();
        let h = crate::scene::render_rig_with_speech_and_shadow(
            &rig,
            &look,
            None,
            None,
            None,
            scale,
            &occ,
            ShadowStyle::NeutralHalo,
        )
        .unwrap();
        let (db, dr) = classify(&d.frame);
        let (hb, hr) = classify(&h.frame);
        assert!(
            db > 0 && dr == 0,
            "scene Dark scale={scale}: db={db}, dr={dr}"
        );
        assert!(
            hb > 0 && hr > 0,
            "scene NeutralHalo scale={scale}: hb={hb}, hr={hr}"
        );
        let diff_px = d
            .frame
            .rgba
            .chunks_exact(4)
            .zip(h.frame.rgba.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            diff_px > hb,
            "scene scale={scale} 差异像素应大于主体像素：{diff_px} <= {hb}"
        );
    }
}
