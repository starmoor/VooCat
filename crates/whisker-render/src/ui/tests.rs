//! Windows 专属 UI 主题、控件渲染与弹出菜单排版单元测试（可在 macOS 离线执行）。

use std::io::ErrorKind;

use crate::{
    canvas::Canvas,
    text::{self, Font},
};

use super::{
    CardSpec, DividerSpec, InputSpec, PanelSurface, SEQUOIA, SEQUOIA_DARK, Theme, UiRect, colorref,
    controls::{
        ButtonKind, ControlState, SegmentedState, ToggleAlign, render_button_frame,
        render_checkbox_frame, render_panel_bg, render_panel_bg_with_backdrop,
        render_segmented_frame, render_toggle_frame,
    },
    menu::{
        DEFAULT_BG_ALPHA, DEFAULT_FONT_SIZE, MAX_FONT_SIZE, MIN_FONT_SIZE, MenuItem, MenuLayout,
        MenuRender, MenuStyle, blur_backdrop, fit_single_line, parse_items, render_menu,
    },
    primitives::{ShadowSpec, draw_bottom_shade, draw_outer_shadow, draw_soft_shadow},
    safe_scale,
};

#[test]
fn colorref_packs_rgb_in_win32_order() {
    assert_eq!(colorref([0x12, 0x34, 0x56, 0xFF]), 0x0056_3412);
    assert_eq!(colorref(SEQUOIA.window_bg), 0x00F7_F5F5);
    assert_eq!(colorref(SEQUOIA_DARK.window_bg), 0x0027_2424);
}

#[test]
fn sequoia_light_and_dark_themes_have_expected_polarity() {
    assert!(!SEQUOIA.is_dark());
    assert!(SEQUOIA_DARK.is_dark());
    assert_eq!(Theme::sequoia(false), &SEQUOIA);
    assert_eq!(Theme::sequoia(true), &SEQUOIA_DARK);
    assert!(SEQUOIA.text_primary[0] < SEQUOIA.window_bg[0]);
    assert!(SEQUOIA_DARK.text_primary[0] > SEQUOIA_DARK.window_bg[0]);
    assert!(SEQUOIA_DARK.card_bg[0] > SEQUOIA_DARK.window_bg[0]);
    assert!(SEQUOIA_DARK.input_bg[0] < SEQUOIA_DARK.card_bg[0]);
}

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
fn control_frames_match_exact_pixel_size_in_light_and_dark_themes() {
    let st = ControlState {
        hovered: true,
        checked: true,
        focused: true,
        ..ControlState::default()
    };
    for theme in [&SEQUOIA, &SEQUOIA_DARK] {
        let btn = render_button_frame(113, 39, 1.5, theme.card_bg, theme, ButtonKind::Primary, st)
            .unwrap();
        assert_eq!((btn.width, btn.height), (113, 39));

        let tog = render_toggle_frame(211, 37, 1.5, theme.card_bg, theme, ToggleAlign::Right, st)
            .unwrap();
        assert_eq!((tog.width, tog.height), (211, 37));

        let chk = render_checkbox_frame(160, 31, 1.5, theme.card_bg, theme, st).unwrap();
        assert_eq!((chk.width, chk.height), (160, 31));

        let seg = render_segmented_frame(
            245,
            39,
            1.5,
            theme.card_bg,
            theme,
            SegmentedState {
                count: 3,
                selected: 1,
                hovered: Some(2),
                pressed: None,
                focused: true,
                disabled: false,
            },
        )
        .unwrap();
        assert_eq!((seg.width, seg.height), (245, 39));

        let cards = [CardSpec::new(16.0, 16.0, 260.0, 120.0)];
        let divs = [DividerSpec {
            x0: 28.0,
            x1: 264.0,
            y: 60.0,
        }];
        let inputs = [InputSpec::new(28.0, 74.0, 220.0, 28.0, true, true)];
        let panel = render_panel_bg(
            450,
            240,
            1.5,
            theme,
            &PanelSurface {
                bg: theme.window_bg,
                cards: &cards,
                dividers: &divs,
                inputs: &inputs,
            },
        )
        .unwrap();
        assert_eq!((panel.width, panel.height), (450, 240));
        assert_eq!(&panel.rgba[..3], &theme.window_bg[..3]);
    }
}

#[test]
fn open_owned_enforces_limit_type_and_isolation() {
    let kind = |p: &str, max| Font::open_owned(p, 0, max).err().map(|e| e.kind());
    let dir = std::env::temp_dir();
    assert_eq!(
        kind(&dir.to_string_lossy(), 64),
        Some(ErrorKind::InvalidInput)
    );
    let tmp = dir.join(format!("voocat_font_test_{}.ttf", std::process::id()));
    let s = tmp.to_string_lossy();
    std::fs::write(&tmp, [0u8; 32]).unwrap();
    let res = (kind(&s, 16), kind(&s, 64));
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(res, (Some(ErrorKind::InvalidData), Some(ErrorKind::Other)));
    let cap = 2 << 20;
    let src = [
        "/System/Library/Fonts/Geneva.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ]
    .into_iter()
    .find(|p| std::fs::metadata(p).is_ok_and(|m| m.len() <= cap));
    if let Some(src) = src {
        std::fs::copy(src, &tmp).unwrap();
        let font = Font::open_owned(&s, 0, cap);
        let _ = std::fs::write(&tmp, [0u8; 16]);
        let _ = std::fs::remove_file(&tmp);
        let font = font.expect("读入受限字体副本");
        assert!(text::layout(&font, 12.0, "A", 100.0).width > 0.0);
    }
}

#[test]
fn draw_weighted_matches_draw_at_zero_and_thickens_without_vertical_bleed() {
    let Ok(font) = Font::load_system() else {
        return;
    };
    let laid = text::layout(&font, 14.0, "设置", 200.0);
    let mut base = crate::canvas::Canvas::new(128, 64, 1.0).unwrap();
    text::draw(
        &mut base,
        &font,
        &laid,
        (12.0, 12.0),
        tiny_skia::Color::BLACK,
    );
    let base_f = base.into_frame();

    let mut zero = crate::canvas::Canvas::new(128, 64, 1.0).unwrap();
    text::draw_weighted(
        &mut zero,
        &font,
        &laid,
        (12.0, 12.0),
        tiny_skia::Color::BLACK,
        0.0,
    );
    assert_eq!(zero.into_frame().rgba, base_f.rgba);

    let mut bold = crate::canvas::Canvas::new(128, 64, 1.0).unwrap();
    text::draw_weighted(
        &mut bold,
        &font,
        &laid,
        (12.0, 12.0),
        tiny_skia::Color::BLACK,
        0.75,
    );
    let bold_f = bold.into_frame();
    let sum_a = |f: &crate::frame::Frame| -> u64 {
        f.rgba
            .iter()
            .skip(3)
            .step_by(4)
            .map(|&a| u64::from(a))
            .sum()
    };
    assert!(sum_a(&bold_f) > sum_a(&base_f));
    let (_, bt, _, bb) = base_f.opaque_bounds().unwrap();
    let (_, wt, _, wb) = bold_f.opaque_bounds().unwrap();
    assert_eq!((bt, bb), (wt, wb));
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

#[test]
fn primitives_guard_narrow_and_invalid_shadow_inputs() {
    let mut cv = Canvas::new(16, 16, 1.0).expect("测试画布");
    let narrow = UiRect::new(2.0, 2.0, 2.0, 10.0);
    draw_bottom_shade(&mut cv, narrow, 4.0, [0, 0, 0, 255]);
    draw_bottom_shade(
        &mut cv,
        UiRect::new(0.0, 0.0, f32::NAN, 4.0),
        2.0,
        [0, 0, 0, 255],
    );
    let sp = |layers, spread, offset_y, max_alpha| ShadowSpec {
        layers,
        spread,
        offset_y,
        max_alpha,
    };
    let bad_specs = [
        sp(0, 4.0, 2.0, 0.5),
        sp(4, f32::NAN, 2.0, 0.5),
        sp(4, -1.0, 2.0, 0.5),
        sp(4, 4.0, f32::INFINITY, 0.5),
        sp(4, 4.0, 2.0, 0.0),
    ];
    let ok_rect = UiRect::new(2.0, 2.0, 8.0, 8.0);
    for spec in bad_specs {
        draw_soft_shadow(&mut cv, ok_rect, 2.0, spec);
    }
    draw_outer_shadow(&mut cv, ok_rect, 2.0, &[]);
    draw_outer_shadow(&mut cv, ok_rect, 2.0, &bad_specs);
    draw_outer_shadow(&mut cv, ok_rect, -1.0, &[sp(2, 2.0, 1.0, 0.4)]);
    assert!(cv.into_frame().rgba.iter().all(|&b| b == 0));
    assert!(
        render_button_frame(
            2,
            10,
            1.0,
            SEQUOIA.window_bg,
            &SEQUOIA,
            ButtonKind::Secondary,
            ControlState::default()
        )
        .is_some()
    );
}
