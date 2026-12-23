//! 弹出菜单排版、命中测试、工作区定位与高斯模糊背板单元测试。

mod render;

use crate::text::Font;

use crate::ui::{
    SEQUOIA,
    menu::{
        DEFAULT_BG_ALPHA, DEFAULT_FONT_SIZE, MAX_FONT_SIZE, MIN_FONT_SIZE, MenuLayout, MenuRender,
        MenuStyle, parse_items, render_menu,
    },
    safe_scale,
};

#[test]
fn menu_style_sanitizes_font_size_and_preserves_defaults() {
    let def = MenuStyle::default();
    assert_eq!(def.bg_alpha, 204);
    assert_eq!(def.bg_alpha, DEFAULT_BG_ALPHA);
    assert_eq!(def.font_size, 17.0);
    assert_eq!(def.font_size, DEFAULT_FONT_SIZE);
    assert_eq!(
        MenuStyle {
            bg_alpha: 120,
            font_size: f32::NAN,
            ..MenuStyle::default()
        }
        .sanitized()
        .font_size,
        DEFAULT_FONT_SIZE
    );
    assert_eq!(
        MenuStyle {
            bg_alpha: 120,
            font_size: 2.0,
            ..MenuStyle::default()
        }
        .sanitized()
        .font_size,
        MIN_FONT_SIZE
    );
    assert_eq!(
        MenuStyle {
            bg_alpha: 120,
            font_size: 99.0,
            ..MenuStyle::default()
        }
        .sanitized()
        .font_size,
        MAX_FONT_SIZE
    );
}

#[test]
fn parse_menu_items_handles_separator_and_check_prefix() {
    let items = parse_items(&["[x] 免打扰", "-", "设置…"]);
    assert_eq!(items.len(), 3);
    assert!(items[0].checked && items[0].enabled && !items[0].separator);
    assert_eq!(items[0].label, "免打扰");
    assert!(items[1].separator && !items[1].enabled);
    assert!(!items[2].checked && items[2].enabled && items[2].label == "设置…");
}

#[test]
fn menu_layout_hit_test_step_and_edge_placement() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let items = parse_items(&["[x] 免打扰（固定空白区）", "-", "设置…", "退出 VooCat"]);
    let layout = MenuLayout::compute(&items, &font);
    assert!(layout.has_check_col);
    assert_eq!(layout.item_h, 25.0);
    assert!(layout.item_rects[1].is_none());
    assert_eq!(layout.first_enabled(), Some(0));
    assert_eq!(layout.last_enabled(), Some(3));
    assert_eq!(layout.step_enabled(Some(0), 1), Some(2));
    assert_eq!(layout.step_enabled(Some(2), -1), Some(0));
    assert_eq!(layout.step_enabled(Some(0), -1), Some(3));
    assert_eq!(layout.step_enabled(Some(3), 1), Some(0));

    let r2 = layout.item_rects[2].expect("设置项存在");
    assert_eq!(layout.hit_test(r2.x + 10.0, r2.y + 8.0), Some(2));
    assert_eq!(layout.hit_test(1.0, 1.0), None);

    let work = [0, 0, 1920, 1080];
    let (x, y) = layout.place_in_work_area(1910, 1070, work, 1.0);
    let panel_right = x as f32 + layout.panel.right();
    let panel_bottom = y as f32 + layout.panel.bottom();
    assert!(panel_right <= 1920.0, "panel_right={panel_right}");
    assert!(panel_bottom <= 1080.0, "panel_bottom={panel_bottom}");

    let style = MenuStyle::default();
    let frame = render_menu(
        &items,
        &layout,
        &font,
        MenuRender {
            hovered: Some(2),
            pressed: None,
            scale: 2.0,
            theme: &SEQUOIA,
            style,
            embolden: 0.0,
            backdrop: None,
        },
    )
    .expect("渲染菜单");
    let (pw, ph) = layout.pixel_size(2.0);
    assert_eq!((frame.width, frame.height), (pw, ph));
    assert!(frame.rgba.iter().skip(3).step_by(4).any(|&a| a > 200));
}

#[test]
fn menu_font_size_scales_row_height_and_alpha_avoids_shadow_bleed() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let items = parse_items(&["设置", "-", "退出"]);
    let small = MenuLayout::compute_with_style(
        &items,
        &font,
        MenuStyle {
            bg_alpha: DEFAULT_BG_ALPHA,
            font_size: 10.0,
            ..MenuStyle::default()
        },
    );
    let base = MenuLayout::compute(&items, &font);
    let big = MenuLayout::compute_with_style(
        &items,
        &font,
        MenuStyle {
            bg_alpha: DEFAULT_BG_ALPHA,
            font_size: 19.5,
            ..MenuStyle::default()
        },
    );
    let compact = MenuLayout::compute_with_style(
        &items,
        &font,
        MenuStyle {
            bg_alpha: DEFAULT_BG_ALPHA,
            font_size: 19.5,
            item_h_ratio: 1.32,
            ..MenuStyle::default()
        },
    );
    assert_eq!(small.font_size, 10.0);
    assert_eq!(base.font_size, 17.0);
    assert_eq!(big.font_size, 19.5);
    assert_eq!(small.item_h, 18.0);
    assert_eq!(base.item_h, 25.0);
    assert_eq!(big.item_h, 28.0);
    assert_eq!(compact.item_h, 26.0);
    assert!(small.panel.h < base.panel.h && base.panel.h < big.panel.h);

    let style = MenuStyle {
        bg_alpha: 140,
        font_size: DEFAULT_FONT_SIZE,
        ..MenuStyle::default()
    };
    let frame = render_menu(
        &items,
        &base,
        &font,
        MenuRender {
            hovered: None,
            pressed: None,
            scale: 1.0,
            theme: &SEQUOIA,
            style,
            embolden: 0.0,
            backdrop: None,
        },
    )
    .expect("渲染半透明菜单");
    // 面板右侧留白处无文字与分隔线，镂空阴影后 alpha 应精准等于 140。
    let sx = (base.panel.right() - 10.0) as u32;
    let sy = (base.item_rects[0].unwrap().y + 12.0) as u32;
    let alpha = frame.rgba[((sy * frame.width + sx) * 4 + 3) as usize];
    assert!(
        (alpha as i32 - 140).abs() <= 1,
        "expected pure alpha ~140 without shadow bleed, got {alpha}"
    );
}

#[test]
fn safe_scale_bounds_and_place_in_work_area_saturate() {
    assert_eq!(safe_scale(0.01), 0.25);
    assert_eq!(safe_scale(100.0), 16.0);
    assert_eq!(safe_scale(f32::NAN), 1.0);
    assert_eq!(safe_scale(f32::INFINITY), 1.0);
    assert_eq!(safe_scale(-2.0), 1.0);
    assert_eq!(safe_scale(2.0), 2.0);

    let Ok(font) = Font::load_system() else {
        return;
    };
    let items = parse_items(&["设置…"]);
    let layout = MenuLayout::compute(&items, &font);
    let _ = layout.place_in_work_area(
        i32::MAX,
        i32::MAX,
        [i32::MIN, i32::MIN, i32::MAX, i32::MAX],
        1e6,
    );
    let _ = layout.place_in_work_area(
        i32::MIN,
        i32::MIN,
        [i32::MIN, i32::MIN, i32::MIN + 10, i32::MIN + 10],
        0.01,
    );
    let _ = layout.place_in_work_area(
        i32::MAX,
        i32::MIN,
        [i32::MAX - 5, i32::MIN, i32::MAX, i32::MIN + 5],
        f32::NAN,
    );
}

#[test]
fn menu_layout_and_primitives_guard_non_finite_and_empty_inputs() {
    use crate::canvas::Canvas;
    use crate::ui::{
        UiRect,
        menu::fit_single_line,
        primitives::{draw_checkmark, draw_divider_with_color, draw_rounded_stroke},
    };

    let Ok(font) = Font::load_system() else {
        return;
    };
    let long = "超长菜单项".repeat(40);
    let raw = ["", long.as_str()];
    let items = parse_items(&raw);
    for bad_w in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -100.0] {
        let lay = MenuLayout::compute_with_min_width(&items, &font, MenuStyle::default(), bad_w);
        assert!(lay.canvas_w.is_finite() && lay.canvas_h.is_finite());
        assert!(lay.panel.w >= 80.0 && lay.panel.w <= 4096.0);
    }

    // 空标签在非有限或负 max_w 下不应产出省略号。
    let empty_nan = fit_single_line(&font, 14.0, "", f32::NAN);
    assert!(empty_nan.lines.iter().all(|l| l.is_empty()));
    let empty_neg = fit_single_line(&font, 14.0, "", -10.0);
    assert!(empty_neg.lines.iter().all(|l| l.is_empty()));

    // 图元绘制面对 NaN 或非正线宽时安全 no-op。
    let mut cv = Canvas::new_pixels(32, 32, 1.0).unwrap();
    draw_rounded_stroke(
        &mut cv,
        UiRect::new(2.0, 2.0, 20.0, 20.0),
        4.0,
        f32::NAN,
        [0; 4],
    );
    draw_rounded_stroke(
        &mut cv,
        UiRect::new(2.0, 2.0, 20.0, 20.0),
        4.0,
        -1.0,
        [0; 4],
    );
    draw_divider_with_color(&mut cv, 0.0, 20.0, f32::NAN, [0; 4]);
    draw_checkmark(&mut cv, 10.0, 10.0, f32::NAN, 1.5, [0; 4]);
    draw_checkmark(&mut cv, 10.0, 10.0, 8.0, -1.0, [0; 4]);
}
