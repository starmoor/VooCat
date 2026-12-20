//! UI 主题配色、控件尺寸渲染、字体加载隔离与投影基元边界单元测试。

use std::io::ErrorKind;

use crate::{
    canvas::Canvas,
    text::{self, Font},
};

use crate::ui::{
    CardSpec, DividerSpec, InputSpec, PanelSurface, SEQUOIA, SEQUOIA_DARK, Theme, UiRect, colorref,
    controls::{
        ButtonKind, ControlState, SegmentedState, ToggleAlign, render_button_frame,
        render_checkbox_frame, render_panel_bg, render_segmented_frame, render_toggle_frame,
    },
    primitives::{ShadowSpec, draw_bottom_shade, draw_outer_shadow, draw_soft_shadow},
};

#[test]
fn colorref_packs_rgb_in_win32_order() {
    assert_eq!(colorref([0x12, 0x34, 0x56, 0xFF]), 0x0056_3412);
    assert_eq!(colorref(SEQUOIA.window_bg), 0x00F8_F6F6);
    assert_eq!(colorref(SEQUOIA_DARK.window_bg), 0x0027_2424);
}

#[test]
fn sequoia_light_and_dark_themes_have_expected_polarity() {
    assert!(!SEQUOIA.is_dark());
    assert!(SEQUOIA_DARK.is_dark());
    assert_eq!(Theme::sequoia(false), &SEQUOIA);
    assert_eq!(Theme::sequoia(true), &SEQUOIA_DARK);
    assert!(SEQUOIA.text_primary[0] < SEQUOIA.window_bg[0]);
    assert!(SEQUOIA.sidebar_bg[0] < SEQUOIA.window_bg[0]);
    assert!(SEQUOIA.card_bg[0] < SEQUOIA.window_bg[0]);
    assert!(SEQUOIA.input_bg[0] > SEQUOIA.card_bg[0]);
    assert!(SEQUOIA_DARK.text_primary[0] > SEQUOIA_DARK.window_bg[0]);
    assert!(SEQUOIA_DARK.sidebar_bg[0] > SEQUOIA_DARK.window_bg[0]);
    assert!(SEQUOIA_DARK.card_bg[0] > SEQUOIA_DARK.window_bg[0]);
    assert!(SEQUOIA_DARK.input_bg[0] < SEQUOIA_DARK.card_bg[0]);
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
