//! 弹出菜单高斯模糊背板裁剪、禁用项绘制与超长标签截断回归测试。

use crate::text::Font;

use crate::ui::{
    PanelSurface, SEQUOIA,
    controls::render_panel_bg_with_backdrop,
    menu::{
        DEFAULT_FONT_SIZE, MenuItem, MenuLayout, MenuRender, MenuStyle, blur_backdrop,
        fit_single_line, parse_items, render_menu,
    },
};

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
                ..MenuStyle::default()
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
            has_submenu: false,
        },
        MenuItem {
            label: "禁用项测试",
            checked: false,
            enabled: false,
            separator: false,
            has_submenu: false,
        },
        MenuItem {
            label: long,
            checked: true,
            enabled: true,
            separator: false,
            has_submenu: false,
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
