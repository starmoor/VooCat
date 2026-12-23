//! 番茄钟独立迷你计时浮窗的字体创建、控制按钮布局与倒计时进度叠加绘制辅助。

use whisker_render::{
    canvas::Canvas,
    frame::Frame,
    ui::{PanelSurface, Theme, UiRect, controls::ButtonKind, primitives::draw_rounded_fill},
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, DEFAULT_CHARSET, DT_CENTER, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, FW_BOLD, HFONT, InvalidateRect, OUT_DEFAULT_PRECIS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CreateWindowExW, GetDlgItem, HMENU, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW,
    SetWindowPos, SetWindowTextW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_SETFONT, WS_CHILD, WS_TABSTOP,
    WS_VISIBLE,
};
use windows::core::PCWSTR;

use crate::{
    to_wide,
    ui::{
        CompositedLabel, SurfaceRole,
        floating_shell::{paint_shell_frame_with, title_rect},
        scale_dpi, theme,
        widgets::{self, WidgetKind, composite_premul_over},
    },
};

use super::{
    CLIENT_W, ID_BTN_SKIP, ID_BTN_STOP, ID_BTN_TOGGLE, MiniPomodoroPhase, MiniPomodoroSnapshot,
    with_state,
};

/// 倒计时数字显示区逻辑边界 `(left, top, right, bottom)`；`top = 32` 完全避开顶部标题与关闭按钮（底边 `31`）。
pub(super) const MINI_TIME_RECT: (i32, i32, i32, i32) = (12, 32, CLIENT_W - 12, 64);
/// 底部进度条逻辑矩形 `(x, y, w, h)`。
pub(super) const MINI_PROGRESS_RECT: (i32, i32, i32, i32) = (14, 66, CLIENT_W - 28, 3);
/// 底部三枚控制按钮逻辑坐标与尺寸。
pub(super) const MINI_BTN_Y: i32 = 74;
pub(super) const MINI_BTN_W: i32 = 58;
pub(super) const MINI_BTN_H: i32 = 22;
pub(super) const MINI_BTN_XS: [i32; 3] = [12, 76, 140];

pub(super) unsafe fn create_timer_font(dpi: i32) -> HFONT {
    let face = to_wide("Segoe UI");
    let (h, w) = (-scale_dpi(26, dpi), FW_BOLD.0 as i32);
    unsafe {
        CreateFontW(
            h,
            0,
            0,
            0,
            w,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            PCWSTR(face.as_ptr()),
        )
    }
}

pub(super) fn scaled_rect(l: i32, t: i32, r: i32, b: i32, dpi: i32) -> RECT {
    RECT {
        left: scale_dpi(l, dpi),
        top: scale_dpi(t, dpi),
        right: scale_dpi(r, dpi),
        bottom: scale_dpi(b, dpi),
    }
}

pub(super) unsafe fn create_buttons(
    hwnd: HWND,
    inst: HINSTANCE,
    dpi: i32,
    snap: MiniPomodoroSnapshot,
) {
    let style = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32);
    let (class, font) = (
        to_wide("BUTTON"),
        with_state(|s| s.fonts.caption).unwrap_or_default(),
    );
    for (id, label, lx, kind) in [
        (
            ID_BTN_TOGGLE,
            snap.pause_button_label(),
            MINI_BTN_XS[0],
            ButtonKind::Primary,
        ),
        (ID_BTN_SKIP, "跳过", MINI_BTN_XS[1], ButtonKind::Secondary),
        (ID_BTN_STOP, "停止", MINI_BTN_XS[2], ButtonKind::Secondary),
    ] {
        let wide = to_wide(label);
        let ctrl = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class.as_ptr()),
                PCWSTR(wide.as_ptr()),
                style,
                scale_dpi(lx, dpi),
                scale_dpi(MINI_BTN_Y, dpi),
                scale_dpi(MINI_BTN_W, dpi),
                scale_dpi(MINI_BTN_H, dpi),
                Some(hwnd),
                Some(HMENU(id as *mut core::ffi::c_void)),
                Some(inst),
                None,
            )
            .unwrap_or_default()
        };
        if !ctrl.is_invalid() {
            unsafe {
                widgets::attach_widget(
                    ctrl,
                    WidgetKind::Push {
                        kind,
                        bg: SurfaceRole::Window,
                    },
                    false,
                );
                if !font.is_invalid() {
                    SendMessageW(
                        ctrl,
                        WM_SETFONT,
                        Some(WPARAM(font.0 as usize)),
                        Some(LPARAM(1)),
                    );
                }
            }
        }
    }
}

pub(super) unsafe fn layout_buttons(hwnd: HWND, dpi: i32) {
    for (id, lx) in [
        (ID_BTN_TOGGLE, MINI_BTN_XS[0]),
        (ID_BTN_SKIP, MINI_BTN_XS[1]),
        (ID_BTN_STOP, MINI_BTN_XS[2]),
    ] {
        if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) } {
            unsafe {
                let _ = SetWindowPos(
                    ctrl,
                    None,
                    scale_dpi(lx, dpi),
                    scale_dpi(MINI_BTN_Y, dpi),
                    scale_dpi(MINI_BTN_W, dpi),
                    scale_dpi(MINI_BTN_H, dpi),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

pub(super) unsafe fn sync_toggle_label(hwnd: HWND, snap: MiniPomodoroSnapshot) {
    if let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), ID_BTN_TOGGLE) } {
        let wide = to_wide(snap.pause_button_label());
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(ctrl), None, false);
        }
    }
}

fn overlay_progress_bar(frame: &mut Frame, snap: MiniPomodoroSnapshot, scale: f32, t: &Theme) {
    let Some(mut cv) = Canvas::new_pixels(frame.width, frame.height, scale) else {
        return;
    };
    let track = if t.is_dark() {
        [255, 255, 255, 36]
    } else {
        [0, 0, 0, 26]
    };
    let accent = if snap.paused || snap.phase == MiniPomodoroPhase::Idle {
        [155, 147, 138, 220]
    } else if snap.phase == MiniPomodoroPhase::Focus {
        [217, 146, 69, 240]
    } else {
        [106, 182, 130, 240]
    };
    let (bx, by, bw, bh) = (
        MINI_PROGRESS_RECT.0 as f32,
        MINI_PROGRESS_RECT.1 as f32,
        MINI_PROGRESS_RECT.2 as f32,
        MINI_PROGRESS_RECT.3 as f32,
    );
    draw_rounded_fill(&mut cv, UiRect::new(bx, by, bw, bh), 1.5, track);
    let ratio = (snap.progress_permille.min(1000) as f32) / 1000.0;
    if ratio > 0.005 {
        draw_rounded_fill(
            &mut cv,
            UiRect::new(bx, by, (bw * ratio).max(3.0), bh),
            1.5,
            accent,
        );
    }
    let overlay = cv.into_frame();
    composite_premul_over(frame, &overlay);
}

pub(super) unsafe fn paint_mini_window(
    hwnd: HWND,
    snap: MiniPomodoroSnapshot,
    dpi: i32,
    acrylic: bool,
    hovered: bool,
    caption_f: HFONT,
    timer_f: HFONT,
) {
    let time_text = snap.format_mm_ss();
    let t = theme::current();
    let surface = PanelSurface {
        bg: t.window_bg,
        cards: &[],
        dividers: &[],
        inputs: &[],
    };
    let (tx, ty, tw, th) = title_rect(CLIENT_W);
    let title_rc = scaled_rect(tx, ty, tx + tw, ty + th, dpi);
    let time_rc = scaled_rect(
        MINI_TIME_RECT.0,
        MINI_TIME_RECT.1,
        MINI_TIME_RECT.2,
        MINI_TIME_RECT.3,
        dpi,
    );
    let labels = [
        CompositedLabel::left(title_rc, caption_f, t.text_secondary, snap.phase_label()),
        CompositedLabel {
            rect: time_rc,
            font: timer_f,
            color: if snap.paused {
                t.text_secondary
            } else {
                t.text_primary
            },
            text: &time_text,
            flags: (DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX).0,
        },
    ];
    unsafe {
        paint_shell_frame_with(
            hwnd,
            dpi,
            CLIENT_W,
            acrylic,
            hovered,
            &surface,
            &labels,
            |frame, scale, theme| overlay_progress_bar(frame, snap, scale, theme),
        );
    }
}
