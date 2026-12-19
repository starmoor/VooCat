//! 窗后阴影样式、DPI 缩放外描边宽度与暗色剪影不变性单元测试。

use super::*;

fn make_dot_canvas(size: u32, scale: f32, x0: usize, y0: usize, side: usize) -> Canvas {
    let mut cv = Canvas::new_pixels(size, size, scale).unwrap();
    let data = cv.pixmap.data_mut();
    for y in y0..y0 + side {
        for x in x0..x0 + side {
            let i = (y * size as usize + x) * 4;
            data[i..i + 4].copy_from_slice(&[240, 160, 40, 255]);
        }
    }
    cv
}

#[test]
fn halo_radius_scales_with_dpi_and_guards_invalid_values() {
    assert_eq!(halo_radius_px(1.0), 1);
    assert_eq!(halo_radius_px(1.25), 1);
    assert_eq!(halo_radius_px(1.5), 2);
    assert_eq!(halo_radius_px(2.0), 2);
    assert_eq!(halo_radius_px(3.0), 3);
    assert_eq!(halo_radius_px(10.0), MAX_HALO_RADIUS_PX);
    assert_eq!(halo_radius_px(0.0), 1);
    assert_eq!(halo_radius_px(-2.0), 1);
    assert_eq!(halo_radius_px(f32::NAN), 1);
    assert_eq!(halo_radius_px(f32::INFINITY), 1);
}

#[test]
fn neutral_halo_dark_body_and_dpi_scaled_rim() {
    // 1x：外描边宽度为 1 物理像素（距中心块 1px 亮、2px 透明）。
    let mut cv1 = make_dot_canvas(11, 1.0, 4, 4, 3);
    cv1.shadow_pixel_rects_with_style_and_scale(
        &[(0, 0, 11, 11)],
        NEUTRAL_HALO_BASE_ALPHA,
        ShadowStyle::NeutralHalo,
        1.0,
    );
    let f1 = cv1.into_frame();
    assert_eq!(f1.pixel(5, 5), Some([6, 7, 9, 66]), "深色主体应接近 Dark");
    assert!(f1.pixel(3, 5).unwrap()[3] > 0, "1x 距边 1px 应有浅色描边");
    assert_eq!(f1.pixel(2, 5).unwrap()[3], 0, "1x 距边 2px 不应有描边");

    // 2x：外描边宽度为 2 物理像素（距中心块 1px 与 2px 均亮、3px 透明）。
    let mut cv2 = make_dot_canvas(11, 2.0, 4, 4, 3);
    cv2.shadow_pixel_rects_with_style_and_scale(
        &[(0, 0, 11, 11)],
        NEUTRAL_HALO_BASE_ALPHA,
        ShadowStyle::NeutralHalo,
        2.0,
    );
    let f2 = cv2.into_frame();
    assert!(f2.pixel(3, 5).unwrap()[3] > 0, "2x 距边 1px 应有浅色描边");
    assert!(f2.pixel(2, 5).unwrap()[3] > 0, "2x 距边 2px 应有浅色描边");
    assert_eq!(f2.pixel(1, 5).unwrap()[3], 0, "2x 距边 3px 不应有描边");
    // 深体浅边：描边明显亮于深色主体。
    let body = f2.pixel(5, 5).unwrap();
    let rim = f2.pixel(2, 5).unwrap();
    assert!(rim[0] > body[0] * 4 && rim[1] > body[1] * 4 && rim[2] > body[2] * 4);
}

#[test]
fn dark_style_is_invariant_across_dpi_scale() {
    let mut a = make_dot_canvas(9, 1.0, 3, 3, 3);
    a.shadow_pixel_rects(&[(0, 0, 9, 9)], 0.24);
    let mut b = make_dot_canvas(9, 2.5, 3, 3, 3);
    b.shadow_pixel_rects_with_style_and_scale(&[(0, 0, 9, 9)], 0.24, ShadowStyle::Dark, 2.5);
    assert_eq!(a.into_frame().rgba, b.into_frame().rgba);
}
