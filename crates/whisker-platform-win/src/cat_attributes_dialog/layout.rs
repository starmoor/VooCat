//! 「猫咪属性面板」原生弹窗几何布局、控件 ID 与子控件缩放辅助。

use whisker_render::ui::{CardSpec, DividerSpec, UiRect, UiThemePreset, controls::ButtonKind};
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, GetDlgItem, IDCANCEL, WINDOW_STYLE, WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};

use crate::ui::{
    ChildSpec, SurfaceRole, move_child,
    segmented::{self, SegmentedSpec},
    spawn_child,
    widgets::{self, WidgetKind},
};

/// 弹窗逻辑客户区宽高（1x DPI）。
pub(super) const CLIENT_W: i32 = 500;
pub(super) const CLIENT_H: i32 = 598;

/// 控件 ID。
pub(super) const ID_THEME_SEG: i32 = 2101;
pub(super) const ID_CLOSE_BTN: i32 = IDCANCEL.0;

/// 卡片水平内边距与可用内容宽。
pub(super) const CARD_X: f32 = 16.0;
pub(super) const CARD_W: f32 = 468.0;
pub(super) const INNER_X: f32 = 32.0;
pub(super) const INNER_W: f32 = 436.0;

/// 顶部主题栏几何。
pub(super) const THEME_LABEL_RECT: UiRect = UiRect::new(18.0, 16.0, 64.0, 26.0);
pub(super) const THEME_SEG_RECT: (i32, i32, i32, i32) = (84, 15, 400, 28);

/// 三张 macOS 15 分组卡片：基础与双层心情卡、公开状态与轻互动卡、体态摘要卡。
pub(super) const CARDS: [CardSpec; 3] = [
    CardSpec::new(CARD_X, 54.0, CARD_W, 182.0),
    CardSpec::new(CARD_X, 248.0, CARD_W, 192.0),
    CardSpec::new(CARD_X, 452.0, CARD_W, 92.0),
];

/// 卡片内部分隔线。
pub(super) const DIVIDERS: [DividerSpec; 3] = [
    DividerSpec {
        x0: INNER_X,
        x1: INNER_X + INNER_W,
        y: 114.0,
    },
    DividerSpec {
        x0: INNER_X,
        x1: INNER_X + INNER_W,
        y: 162.0,
    },
    DividerSpec {
        x0: INNER_X,
        x1: INNER_X + INNER_W,
        y: 412.0,
    },
];

/// 底部提示与关闭按钮位置。
pub(super) const FOOTER_HINT_RECT: UiRect = UiRect::new(18.0, 560.0, 368.0, 20.0);
pub(super) const CLOSE_BTN_RECT: (i32, i32, i32, i32) = (404, 556, 80, 28);

/// 卡片 1：基础资料与双层心情几何。
pub(super) const NAME_RECT: UiRect = UiRect::new(INNER_X, 64.0, 180.0, 22.0);
pub(super) const META_RECT: UiRect = UiRect::new(212.0, 65.0, 256.0, 20.0);
pub(super) const PERSONALITY_RECT: UiRect = UiRect::new(INNER_X, 88.0, INNER_W, 20.0);
pub(super) const MOOD_LABEL_RECT: UiRect = UiRect::new(INNER_X, 122.0, 340.0, 18.0);
pub(super) const MOOD_PCT_RECT: UiRect = UiRect::new(388.0, 122.0, 80.0, 18.0);
pub(super) const MOOD_BAR_RECT: UiRect = UiRect::new(INNER_X, 144.0, INNER_W, 8.0);
pub(super) const AFFECT_LABEL_RECT: UiRect = UiRect::new(INNER_X, 170.0, INNER_W, 18.0);
pub(super) const AFFECT_COL_W: f32 = 136.0;
pub(super) const AFFECT_COL_GAP: f32 = 14.0;
pub(super) const AFFECT_TEXT_Y: f32 = 192.0;
pub(super) const AFFECT_BAR_Y: f32 = 212.0;
pub(super) const AFFECT_BAR_H: f32 = 6.0;

/// 卡片 2：公开状态与轻互动引导几何。
pub(super) const STATUS_HEADER_RECT: UiRect = UiRect::new(INNER_X, 258.0, INNER_W, 18.0);
pub(super) const METER_START_Y: f32 = 282.0;
pub(super) const METER_STRIDE_Y: f32 = 32.0;
pub(super) const METER_BAR_OFFSET_Y: f32 = 19.0;
pub(super) const METER_BAR_H: f32 = 7.0;
pub(super) const CARE_HINT_RECT: UiRect = UiRect::new(INNER_X, 417.0, INNER_W, 18.0);

/// 卡片 3：体态摘要几何。
pub(super) const BODY_HEADER_RECT: UiRect = UiRect::new(INNER_X, 460.0, INNER_W, 18.0);
pub(super) const BODY_COND_RECT: UiRect = UiRect::new(INNER_X, 482.0, 220.0, 18.0);
pub(super) const BODY_WEIGHT_RECT: UiRect = UiRect::new(258.0, 482.0, 210.0, 18.0);
pub(super) const BODY_COL_W: f32 = 210.0;
pub(super) const BODY_COL_GAP: f32 = 16.0;
pub(super) const BODY_METRIC_TEXT_Y: f32 = 506.0;
pub(super) const BODY_METRIC_BAR_Y: f32 = 526.0;
pub(super) const BODY_METRIC_BAR_H: f32 = 6.0;

/// 主题预设索引与枚举双向换算。
pub(super) fn preset_index(preset: UiThemePreset) -> usize {
    UiThemePreset::ALL
        .iter()
        .position(|&p| p == preset)
        .unwrap_or(0)
}

pub(super) fn preset_from_index(idx: usize) -> UiThemePreset {
    UiThemePreset::ALL
        .get(idx)
        .copied()
        .unwrap_or(UiThemePreset::System)
}

/// 创建顶部 5 预设分段切换控件与底部「关闭」按钮。
pub(super) unsafe fn populate_controls(
    hwnd: HWND,
    inst: HINSTANCE,
    dpi: i32,
    fonts: (HFONT, HFONT),
    initial_preset: UiThemePreset,
) {
    let labels: [&str; 5] = [
        UiThemePreset::ALL[0].label(),
        UiThemePreset::ALL[1].label(),
        UiThemePreset::ALL[2].label(),
        UiThemePreset::ALL[3].label(),
        UiThemePreset::ALL[4].label(),
    ];
    let (sx, sy, sw, sh) = THEME_SEG_RECT;
    let seg_spec = SegmentedSpec {
        labels: &labels,
        selected: preset_index(initial_preset),
        bg: SurfaceRole::Window,
        x: sx,
        y: sy,
        w: sw,
        h: sh,
        id: ID_THEME_SEG,
    };
    // SAFETY: 父窗口与模块句柄在当前 UI 线程有效，字体句柄由弹窗状态持有至销毁。
    unsafe {
        let _ = segmented::create_segmented(hwnd, inst, fonts, dpi, &seg_spec);
    }

    let (bx, by, bw, bh) = CLOSE_BTN_RECT;
    let btn_spec = ChildSpec {
        class: "BUTTON",
        text: "关闭",
        style: WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32),
        x: bx,
        y: by,
        w: bw,
        h: bh,
        id: ID_CLOSE_BTN,
    };
    unsafe {
        let close_btn = spawn_child(hwnd, inst, fonts.1, dpi, &btn_spec);
        widgets::attach_widget(
            close_btn,
            WidgetKind::Push {
                kind: ButtonKind::Primary,
                bg: SurfaceRole::Window,
            },
            false,
        );
    }
}

/// 在 `WM_DPICHANGED` 后按新 DPI 重新缩放并定位所有子控件。
pub(super) unsafe fn apply_layout(hwnd: HWND, dpi: i32, fonts: (HFONT, HFONT)) {
    let (sx, sy, sw, sh) = THEME_SEG_RECT;
    let (bx, by, bw, bh) = CLOSE_BTN_RECT;
    unsafe {
        if let Ok(seg) = GetDlgItem(Some(hwnd), ID_THEME_SEG) {
            move_child(seg, dpi, sx, sy, sw, sh);
            segmented::update_style(seg, fonts, dpi);
        }
        if let Ok(btn) = GetDlgItem(Some(hwnd), ID_CLOSE_BTN) {
            move_child(btn, dpi, bx, by, bw, bh);
        }
    }
}
