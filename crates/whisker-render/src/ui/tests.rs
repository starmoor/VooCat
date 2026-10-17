//! 共享 UI 主题、控件渲染与弹出菜单排版单元测试。

use crate::text::Font;

use super::{
    CardSpec, DividerSpec, InputSpec, PanelSurface, SEQUOIA, colorref,
    controls::{
        ButtonKind, ControlState, SegmentedState, ToggleAlign, render_button_frame,
        render_checkbox_frame, render_panel_bg, render_segmented_frame, render_toggle_frame,
    },
    menu::{MenuLayout, parse_items, render_menu},
};

#[test]
fn colorref_packs_rgb_in_win32_order() {
    assert_eq!(colorref([0x12, 0x34, 0x56, 0xFF]), 0x0056_3412);
    assert_eq!(colorref(SEQUOIA.window_bg), 0x00F7_F5F5);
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

    let frame = render_menu(&items, &layout, Some(2), None, &font, 2.0).expect("渲染菜单");
    let (pw, ph) = layout.pixel_size(2.0);
    assert_eq!((frame.width, frame.height), (pw, ph));
    assert!(frame.rgba.iter().skip(3).step_by(4).any(|&a| a > 200));
}

#[test]
fn control_frames_match_exact_pixel_size_at_fractional_dpi() {
    let st = ControlState {
        hovered: true,
        checked: true,
        focused: true,
        ..ControlState::default()
    };
    let btn = render_button_frame(113, 39, 1.5, SEQUOIA.card_bg, ButtonKind::Primary, st).unwrap();
    assert_eq!((btn.width, btn.height), (113, 39));

    let tog = render_toggle_frame(211, 37, 1.5, SEQUOIA.card_bg, ToggleAlign::Right, st).unwrap();
    assert_eq!((tog.width, tog.height), (211, 37));

    let chk = render_checkbox_frame(160, 31, 1.5, SEQUOIA.card_bg, st).unwrap();
    assert_eq!((chk.width, chk.height), (160, 31));

    let seg = render_segmented_frame(
        245,
        39,
        1.5,
        SEQUOIA.card_bg,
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
        &PanelSurface {
            bg: SEQUOIA.window_bg,
            cards: &cards,
            dividers: &divs,
            inputs: &inputs,
        },
    )
    .unwrap();
    assert_eq!((panel.width, panel.height), (450, 240));
}
