//! 调试窗口滚动子视口与固定底栏的 DPI 布局计算。

use std::mem::size_of;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Controls::SetScrollInfo;
use windows::Win32::UI::WindowsAndMessaging::{
    MoveWindow, SB_VERT, SCROLLINFO, SIF_PAGE, SIF_POS, SIF_RANGE, SW_INVALIDATE,
    SW_SCROLLCHILDREN, ScrollWindowEx,
};

use crate::ui::scale_dpi;

use super::super::{CtrlSet, FOOTER_H_LOGICAL, LOG_H_LOGICAL};

pub(super) struct LayoutParams {
    pub(super) client_w: i32,
    pub(super) pane_h: i32,
    pub(super) content_h: i32,
    pub(super) dpi: i32,
    pub(super) old_pos: i32,
    pub(super) new_pos: i32,
}

pub(super) unsafe fn apply_layout(p: &LayoutParams, ctrls: &CtrlSet) {
    let dpi = p.dpi;
    let log_h = scale_dpi(LOG_H_LOGICAL, dpi);
    let footer_h = scale_dpi(FOOTER_H_LOGICAL, dpi);
    let margin = scale_dpi(12, dpi);
    let gap = scale_dpi(10, dpi);
    let log_top = p.pane_h + scale_dpi(5, dpi);
    let log_btn_w = scale_dpi(70, dpi);
    let log_btn_h = scale_dpi(22, dpi);
    let log_btn_gap = scale_dpi(6, dpi);
    let log_copy_x = (p.client_w - margin - log_btn_w).max(margin);
    let log_clear_x = (log_copy_x - log_btn_gap - log_btn_w).max(margin);
    let log_hdr_w = (log_clear_x - gap - margin).max(60);
    // 日志输入框嵌在 `paint_host` 绘制的圆角描边框内（四周留白避开圆角边线）。
    let footer_top = p.pane_h + log_h;
    let log_frame_y = p.pane_h + scale_dpi(31, dpi);
    let log_frame_h = (footer_top - log_frame_y - scale_dpi(6, dpi)).max(24);
    let pad_x = scale_dpi(5, dpi);
    let pad_y = scale_dpi(4, dpi);
    let log_edit_x = margin + pad_x;
    let log_edit_w = (p.client_w - margin * 2 - pad_x * 2).max(40);
    let log_edit_y = log_frame_y + pad_y;
    let log_edit_h = (log_frame_h - pad_y * 2).max(16);

    let btn_h = scale_dpi(28, dpi);
    let btn_y = footer_top + (footer_h - btn_h) / 2;
    let clear_w = scale_dpi(112, dpi);
    let apply_w = scale_dpi(94, dpi);
    let apply_x = (p.client_w - margin - apply_w).max(margin);
    let clear_x = (apply_x - gap - clear_w).max(margin);
    let fb_h = scale_dpi(20, dpi);
    let fb_y = footer_top + (footer_h - fb_h) / 2;
    let fb_w = (clear_x - gap - margin).max(40);
    unsafe {
        if !ctrls.scroll_pane.is_invalid() {
            let _ = MoveWindow(ctrls.scroll_pane, 0, 0, p.client_w, p.pane_h, true);
            let si = SCROLLINFO {
                cbSize: size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                nMin: 0,
                nMax: p.content_h.saturating_sub(1),
                nPage: p.pane_h as u32,
                nPos: p.new_pos,
                nTrackPos: 0,
            };
            SetScrollInfo(ctrls.scroll_pane, SB_VERT, &si, true);
            if p.new_pos != p.old_pos {
                let _ = ScrollWindowEx(
                    ctrls.scroll_pane,
                    0,
                    p.old_pos - p.new_pos,
                    None,
                    None,
                    None,
                    None,
                    SW_SCROLLCHILDREN | SW_INVALIDATE,
                );
            }
            let _ = InvalidateRect(Some(ctrls.scroll_pane), None, false);
        }
        let place = |h: HWND, x, y, w, bh| {
            if !h.is_invalid() {
                let _ = MoveWindow(h, x, y, w, bh, true);
            }
        };
        place(ctrls.log_hdr, margin, log_top, log_hdr_w, log_btn_h);
        place(
            ctrls.btn_log_clear,
            log_clear_x,
            log_top,
            log_btn_w,
            log_btn_h,
        );
        place(
            ctrls.btn_log_copy,
            log_copy_x,
            log_top,
            log_btn_w,
            log_btn_h,
        );
        place(
            ctrls.log_edit,
            log_edit_x,
            log_edit_y,
            log_edit_w,
            log_edit_h,
        );
        place(ctrls.feedback, margin, fb_y, fb_w, fb_h);
        place(ctrls.btn_clear, clear_x, btn_y, clear_w, btn_h);
        place(ctrls.btn_apply, apply_x, btn_y, apply_w, btn_h);
    }
}
