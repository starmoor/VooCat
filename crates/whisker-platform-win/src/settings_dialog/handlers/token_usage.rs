//! 设置面板 Page 3 Card 2「Token 用量」卡片：按今日/累计及分项展示 `in / out / cache_read / cache_write`。

use whisker_platform::settings::{format_token_usage_text, token_usage_loader};
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::SetWindowTextW;
use windows::core::PCWSTR;

use crate::{to_wide, ui::SurfaceRole};

use super::super::controls::{Builder, SS_NOPREFIX_VAL, br};
use super::super::{ID_SEC_TOKEN, ID_TOKEN_NOTE, ID_TOKEN_REFRESH, ID_TOKEN_TEXT};

fn load_formatted_text() -> String {
    let view = token_usage_loader()
        .map(|loader| loader())
        .unwrap_or_default();
    format_token_usage_text(&view)
}

/// 构建 Page 3 Card 2「Token 用量」卡片并加载首帧统计文本。
pub(in crate::settings_dialog) unsafe fn populate_token_usage_card(b: &Builder) {
    let text = load_formatted_text();
    unsafe {
        b.label(ID_SEC_TOKEN, "Token 用量", br(212, 458, 88, 18), true);
        b.label_with(
            ID_TOKEN_NOTE,
            "in/out 与 cache 分项",
            br(304, 459, 200, 16),
            b.fonts.caption,
            SS_NOPREFIX_VAL,
        );
        let _ = b.button(
            ID_TOKEN_REFRESH,
            "刷新",
            br(680, 454, 64, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
        b.label_with(
            ID_TOKEN_TEXT,
            &text,
            br(212, 486, 532, 80),
            b.fonts.caption,
            SS_NOPREFIX_VAL,
        );
    }
}

/// 点击「刷新」按钮时重新读取 Token 用量并更新展示。
pub(super) unsafe fn handle_refresh(hwnd: HWND) {
    let text = load_formatted_text();
    if let Some(ctrl) = unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_TOKEN_TEXT) } {
        let wide = to_wide(&text);
        unsafe {
            let _ = SetWindowTextW(ctrl, PCWSTR(wide.as_ptr()));
            let _ = InvalidateRect(Some(ctrl), None, true);
        }
    }
}
