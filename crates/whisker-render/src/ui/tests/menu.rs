//! 弹出菜单排版、命中测试、工作区定位与高斯模糊背板单元测试。

use crate::text::Font;

use crate::ui::{
    PanelSurface, SEQUOIA,
    controls::render_panel_bg_with_backdrop,
    menu::{
        DEFAULT_BG_ALPHA, DEFAULT_FONT_SIZE, MAX_FONT_SIZE, MIN_FONT_SIZE, MenuItem, MenuLayout,
        MenuRender, MenuStyle, blur_backdrop, fit_single_line, parse_items, render_menu,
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
            font_size: f32::NAN
        }
        .sanitized()
        .font_size,
        DEFAULT_FONT_SIZE
    );
    assert_eq!(
        MenuStyle {
            bg_alpha: 120,
            font_size: 2.0
        }
        .sanitized()
        .font_size,
        MIN_FONT_SIZE
    );
    assert_eq!(
        MenuStyle {
            bg_alpha: 120,
            font_size: 99.0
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
        },
    );
    let base = MenuLayout::compute(&items, &font);
    let big = MenuLayout::compute_with_style(
        &items,
        &font,
        MenuStyle {
            bg_alpha: DEFAULT_BG_ALPHA,
            font_size: 19.5,
        },
    );
    assert_eq!(small.font_size, 10.0);
    assert_eq!(base.font_size, 17.0);
    assert_eq!(big.font_size, 19.5);
    assert_eq!(small.item_h, 18.0);
    assert_eq!(base.item_h, 25.0);
    assert_eq!(big.item_h, 28.0);
    assert!(small.panel.h < base.panel.h && base.panel.h < big.panel.h);

    let style = MenuStyle {
        bg_alpha: 140,
        font_size: DEFAULT_FONT_SIZE,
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
fn blur_backdrop_smooths_edges_and_clips_inside_menu_panel() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let items = parse_items(&["设置", "-", "退出"]);
    let layout = MenuLayout::compute(&items, &font);
    let (pw, ph) = layout.pixel_size(1.0);
    let mut rgba = vec![0u8; (pw * ph * 4) as usize];
    for y in 0..ph {
        for x in 0..pw {
            let i = ((y * pw + x) * 4) as usize;
            let v = if x < pw / 2 { 20 } else { 230 };
            rgba[i..i + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    let src = crate::frame::Frame {
        width: pw,
        height: ph,
        rgba,
    };
    let blurred = blur_backdrop(&src, 1.0);
    let mid = ((ph / 2 * pw + pw / 2) * 4) as usize;
    assert!(
        (60..=190).contains(&blurred.rgba[mid]),
        "mid={}",
        blurred.rgba[mid]
    );
    let frame = render_menu(
        &items,
        &layout,
        &font,
        MenuRender {
            hovered: None,
            pressed: None,
            scale: 1.0,
            theme: &SEQUOIA,
            style: MenuStyle {
                bg_alpha: 180,
                font_size: DEFAULT_FONT_SIZE,
            },
            embolden: 0.0,
            backdrop: Some(&blurred),
        },
    )
    .expect("带高斯模糊背板渲染");
    // 画布最左上角处于投影外围，必须保持全透明，不被矩形背板污染。
    assert_eq!(frame.rgba[3], 0);
    let frosted = render_panel_bg_with_backdrop(
        pw,
        ph,
        1.0,
        &SEQUOIA,
        &PanelSurface {
            bg: SEQUOIA.window_bg,
            cards: &[],
            dividers: &[],
            inputs: &[],
        },
        Some(&blurred),
    )
    .expect("带模糊背板的面板背景");
    // 左侧原为深色 20，经 80% 浅色窗口底色叠加后应落在 (180..=215) 区间。
    assert!(
        (180..=215).contains(&frosted.rgba[0]),
        "r={}",
        frosted.rgba[0]
    );
}

#[test]
fn menu_disabled_item_renders_and_skips_hit_and_long_label_truncates() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let long = "这是一个非常非常长一定会超出弹出菜单最大宽度限制的测试标签文字ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let items = [
        MenuItem {
            label: "可用项",
            checked: false,
            enabled: true,
            separator: false,
        },
        MenuItem {
            label: "禁用项测试",
            checked: false,
            enabled: false,
            separator: false,
        },
        MenuItem {
            label: long,
            checked: true,
            enabled: true,
            separator: false,
        },
    ];
    let layout = MenuLayout::compute(&items, &font);
    assert!(layout.item_rects[1].is_none(), "禁用项不可命中");
    let dis_row = layout.row_rects[1].expect("禁用项应保留绘制矩形");
    assert_eq!(layout.hit_test(dis_row.x + 12.0, dis_row.y + 8.0), None);
    assert_eq!(layout.step_enabled(Some(0), 1), Some(2));

    let frame = render_menu(
        &items,
        &layout,
        &font,
        MenuRender {
            hovered: Some(1),
            pressed: Some(1),
            scale: 1.0,
            theme: &SEQUOIA,
            style: MenuStyle::default(),
            embolden: 0.0,
            backdrop: None,
        },
    )
    .expect("渲染含禁用与超长项菜单");
    // 禁用行内应存在按 text_disabled 绘制的字形像素，且不被悬停态涂成强调色。
    let (mut has_glyph, mut has_accent) = (false, false);
    let x0 = (dis_row.x + 8.0) as u32;
    let x1 = (dis_row.right() - 8.0).min(frame.width as f32) as u32;
    let y0 = dis_row.y as u32;
    let y1 = dis_row.bottom().min(frame.height as f32) as u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * frame.width + x) * 4) as usize;
            let (r, g, b) = (frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2]);
            if b > r.saturating_add(40) {
                has_accent = true;
            }
            if r < 220 && g < 220 && b < 225 {
                has_glyph = true;
            }
        }
    }
    assert!(has_glyph, "禁用项行内未绘制文案像素");
    assert!(!has_accent, "禁用项不应显示悬停/按下强调胶囊");

    // 超长标签（含换行）经 fit_single_line 裁切为单行且宽度不越界。
    let fitted = fit_single_line(&font, layout.font_size, &format!("第一行\n{long}"), 120.0);
    assert_eq!(fitted.lines.len(), 1);
    assert!(fitted.width <= 120.5, "width={}", fitted.width);
    assert!(fitted.lines[0].ends_with('…'));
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
