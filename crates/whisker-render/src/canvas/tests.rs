//! 矢量画布缩放、裁剪与像素遮罩压暗的单元测试。

use super::*;

fn opaque_bounds(f: &Frame) -> Option<(i32, i32, i32, i32)> {
    f.opaque_bounds()
}

#[test]
fn canvas_scales_to_pixels() {
    let cv = Canvas::new(10, 20, 1.5).unwrap();
    assert_eq!(cv.pixel_size(), (15, 30));
    let cv = Canvas::new(10, 20, f32::NAN).unwrap();
    assert_eq!(cv.pixel_size(), (10, 20));
}

#[test]
fn local_transform_runs_before_scale() {
    // 平移 10 个逻辑单位，缩放 3 倍后应落在像素 30 而不是 10 加 30。
    let mut cv = Canvas::new(20, 4, 3.0).unwrap();
    let dot = oval(0.0, 0.0, 1.0, 1.0).unwrap();
    cv.fill(
        &dot,
        Color::from_rgba8(255, 0, 0, 255),
        Transform::from_translate(10.0, 1.0),
    );
    let (l, _, r, _) = opaque_bounds(&cv.into_frame()).unwrap();
    assert!((30..=34).contains(&l) && r <= 34, "bounds {l}..{r}");
}

#[test]
fn mirror_puts_shape_on_the_other_side() {
    let mut cv = Canvas::new(100, 10, 1.0).unwrap();
    let dot = oval(10.0, 2.0, 20.0, 8.0).unwrap();
    cv.fill(
        &dot,
        Color::from_rgba8(255, 0, 0, 255),
        Transform::from_scale(-1.0, 1.0).post_translate(100.0, 0.0),
    );
    let (l, _, r, _) = opaque_bounds(&cv.into_frame()).unwrap();
    assert!(l >= 79 && r <= 90, "bounds {l}..{r}");
}

#[test]
fn clipped_content_follows_clip_transform() {
    // 裁剪形状与内容都平移 50 后，内容要出现在平移后的形状里。
    let mut cv = Canvas::new(100, 10, 1.0).unwrap();
    let clip = oval(0.0, 0.0, 10.0, 10.0).unwrap();
    let t = Transform::from_translate(50.0, 0.0);
    cv.clipped(&clip, t, |layer| {
        let dot = oval(2.0, 2.0, 8.0, 8.0).unwrap();
        layer.fill(
            &dot,
            Color::from_rgba8(255, 0, 0, 255),
            Transform::identity(),
        );
    });
    let f = cv.into_frame();
    let (l, _, r, _) = opaque_bounds(&f).unwrap();
    assert!(l >= 52 && r <= 58, "bounds {l}..{r}");
}

#[test]
fn paths_build_and_pivots_hold() {
    assert!(rounded_rect(0.0, 0.0, 10.0, 10.0, 3.0).is_some());
    // 右在左、下半径超边，都不该 panic。
    assert!(rounded_rect(10.0, 0.0, 0.0, 10.0, 3.0).is_none());
    assert!(rounded_rect(0.0, 0.0, 10.0, 10.0, 99.0).is_some());
    assert!(rounded_tri((0.0, 10.0), (10.0, 10.0), (5.0, 0.0), 2.0).is_some());
    let mut pts = [
        tiny_skia::Point::from_xy(88.0, 120.0),
        tiny_skia::Point::from_xy(88.0, 150.0),
        tiny_skia::Point::from_xy(110.0, 100.0),
    ];
    squash_about((88.0, 150.0), 0.5).map_points(&mut pts[..2]);
    assert_eq!((pts[0].x, pts[0].y), (88.0, 135.0));
    assert_eq!((pts[1].x, pts[1].y), (88.0, 150.0));
    rotate_about((100.0, 100.0), 90.0).map_points(&mut pts[2..]);
    assert!((pts[2].x - 100.0).abs() < 0.01 && (pts[2].y - 110.0).abs() < 0.01);
}

#[test]
fn paint_coverage_blends_source_over() {
    let mut cv = Canvas::new(3, 1, 1.0).unwrap();
    // 底色是预乘的半透明红。
    for px in cv.pixmap.data_mut().chunks_exact_mut(4) {
        px.copy_from_slice(&[128, 0, 0, 128]);
    }
    cv.paint_coverage(
        0,
        0,
        3,
        1,
        &[1.0, 0.5, 0.0],
        Color::from_rgba8(0, 0, 255, 128),
    );
    let px: Vec<[u8; 4]> = cv
        .pixmap
        .data()
        .chunks_exact(4)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect();
    // 源是预乘后的 (0, 0, 128, 128)。全覆盖：源 + 底 × (1 − a)；
    // 半覆盖：源 × 0.5 + 底 × (1 − a × 0.5)；零覆盖不动。
    assert_eq!(
        px,
        vec![[64, 0, 128, 192], [96, 0, 64, 160], [128, 0, 0, 128]]
    );
}

#[test]
fn paint_coverage_clips_at_the_edges() {
    let mut cv = Canvas::new(4, 2, 1.0).unwrap();
    let white = Color::from_rgba8(255, 255, 255, 255);
    // 一块 3×3 的左上角伸到画布外，右下角那块 4×4 伸出右边和下边，都只画落在画布里的像素。
    // 覆盖率表比标称的短也不 panic，画到表尾就停。
    cv.paint_coverage(-2, -1, 3, 3, &[1.0; 9], white);
    cv.paint_coverage(3, 1, 4, 4, &[1.0; 16], white);
    cv.paint_coverage(1, 0, 2, 2, &[1.0], white);
    let lit: Vec<(i32, i32)> = (0..8)
        .filter(|i| cv.pixmap.data()[i * 4 + 3] == 255)
        .map(|i| ((i % 4) as i32, (i / 4) as i32))
        .collect();
    assert_eq!(lit, vec![(0, 0), (1, 0), (0, 1), (3, 1)]);
    // NaN 覆盖率与非有限矩形不能抹掉底色或构造出非法路径。
    cv.paint_coverage(0, 0, 1, 1, &[f32::NAN, f32::NEG_INFINITY], Color::BLACK);
    assert_eq!(cv.pixmap.data()[3], 255);
    assert!(rounded_rect(f32::NAN, 0.0, 10.0, 10.0, 2.0).is_none());
    assert!(rounded_rect(0.0, 0.0, 10.0, 10.0, f32::NAN).is_some());
}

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
fn outlined_union_translucent_has_no_overlap_seam() {
    let mut cv = Canvas::new(40, 40, 1.0).unwrap();
    let a = rounded_rect(4.0, 4.0, 26.0, 26.0, 0.0).unwrap();
    let b = rounded_rect(14.0, 14.0, 36.0, 36.0, 0.0).unwrap();
    let fill = Color::from_rgba8(255, 252, 244, 246);
    let outline = Color::from_rgba8(74, 51, 36, 255);
    cv.outlined_union(&[&a, &b], fill, outline, 2.0, Transform::identity());
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * 40 + x) * 4;
        cv.pixmap.data()[i..i + 4].try_into().unwrap()
    };
    let single = px(8, 8);
    let overlap = px(20, 20);
    let inner_edge = px(14, 20);
    assert_eq!(single[3], 246);
    assert_eq!(overlap, single, "重叠区不应叠色");
    assert_eq!(inner_edge, single, "内部交界不应透出描边");
    assert_eq!(px(3, 10)[3], 255, "外描边应保持不透明");
    assert!(cv.scratch.is_some(), "应归还暂存层复用");
}

#[test]
fn canvas_clamps_scale_and_rejects_oversized_dimensions() {
    assert_eq!(Canvas::new(100, 100, 0.1).unwrap().scale(), 0.25);
    assert_eq!(Canvas::new(100, 100, 100.0).unwrap().scale(), 16.0);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -3.0] {
        assert_eq!(Canvas::new(10, 10, bad).unwrap().scale(), 1.0);
        assert_eq!(Canvas::new_pixels(10, 10, bad).unwrap().scale(), 1.0);
    }
    let huge_scale = Canvas::new(10, 20, 1e5).unwrap();
    assert_eq!(huge_scale.pixel_size(), (160, 320));
    assert!(Canvas::new(100_000, 100_000, 1.0).is_none());
    assert!(Canvas::new(2_000, 100, 16.0).is_none());
    assert!(Canvas::new(8_000, 8_000, 1.0).is_none());
    assert!(Canvas::new_pixels(MAX_CANVAS_DIM + 1, 10, 1.0).is_none());
    assert!(Canvas::new_pixels(8_000, 8_000, 1.0).is_none());
    assert!(Canvas::new_pixels(16_384, 576, 2.0).is_some());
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
