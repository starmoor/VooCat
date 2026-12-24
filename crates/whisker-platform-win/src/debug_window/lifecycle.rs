//! 调试窗口的创建、外框尺寸约束、子控件销毁与跨 DPI 显示器重建辅助。

use std::io;

use windows::Win32::Foundation::{HINSTANCE, HWND, RECT};
use windows::Win32::Graphics::Gdi::{HBRUSH, InvalidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, WNDCLASS_STYLES,
};
use windows::core::PCWSTR;

use crate::{
    to_io, to_wide,
    ui::{
        UiBrushes, UiFonts, apply_window_chrome, cursor_dpi_and_work, init_common_controls,
        outer_size_for_client, scale_dpi, work_area_for_point,
    },
    window_text,
};

use super::{
    CLIENT_H_LOGICAL, CLIENT_W_LOGICAL, CtrlSet, DEBUG_CLASS, DEBUG_EX_STYLE, DEBUG_STYLE,
    DEBUG_WIN, DebugWindow, MIN_CLIENT_H_LOGICAL, NUM_DIRECT, NUM_EDITS, bio_card::NUM_BIO_EDITS,
    handlers, layout, scroll,
};

fn outer_bounds(dpi: i32, work: RECT) -> (i32, i32, i32, i32) {
    let size = |h| outer_size_for_client(CLIENT_W_LOGICAL, h, DEBUG_STYLE, DEBUG_EX_STYLE, dpi);
    let ((rw, rh), (_, mh)) = (size(CLIENT_H_LOGICAL), size(MIN_CLIENT_H_LOGICAL));
    let (ww, wh) = (
        (work.right - work.left).max(320),
        (work.bottom - work.top).max(240),
    );
    let min_h = mh.min(wh);
    (rw.min(ww), rh.min(wh), min_h, wh.max(min_h))
}

/// 销毁调试窗口的 8 个顶层子控件（`scroll_pane` 会级联销毁其内部全部子控件）。
unsafe fn destroy_top_ctrls(c: &CtrlSet) {
    for h in [
        c.scroll_pane,
        c.log_hdr,
        c.btn_log_clear,
        c.btn_log_copy,
        c.log_edit,
        c.feedback,
        c.btn_clear,
        c.btn_apply,
    ] {
        if !h.is_invalid() {
            // SAFETY: 句柄由本线程创建且已校验非空。
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }
}

/// 跨不同 DPI 显示器拖动时按新 DPI 重建字体与子控件，保留快照、未提交脏输入与相对滚动位置。
pub(super) unsafe fn rebuild_for_dpi(hwnd: HWND, new_dpi: i32, suggested: RECT) {
    let prev = DEBUG_WIN
        .try_with(|slot| {
            let g = slot.try_borrow().ok()?;
            let w = g.as_ref()?;
            if w.dpi == new_dpi {
                return None;
            }
            Some((
                w.ctrls,
                w.dpi,
                w.scroll.scroll_pos,
                w.dirty,
                w.bio_dirty,
                w.snapshot.clone(),
            ))
        })
        .ok()
        .flatten();
    let Some((old_ctrls, old_dpi, old_pos, prev_dirty, prev_bio_dirty, prev_snap)) = prev else {
        return;
    };
    let old_max = unsafe { scroll::max_scroll(old_ctrls.scroll_pane, old_dpi) };
    let ratio = if old_max > 0 {
        (old_pos as f32 / old_max as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut dirty_texts: Vec<(usize, String)> = Vec::new();
    for (i, &is_dirty) in prev_dirty.iter().enumerate() {
        if is_dirty {
            let h = if i < NUM_DIRECT {
                old_ctrls.direct_edits[i]
            } else {
                old_ctrls.ov_edits[i - NUM_DIRECT]
            };
            dirty_texts.push((i, unsafe { window_text(h) }));
        }
    }
    let mut dirty_bio_texts: Vec<(usize, String)> = Vec::new();
    for (i, &is_dirty) in prev_bio_dirty.iter().enumerate() {
        if is_dirty {
            dirty_bio_texts.push((i, unsafe { window_text(old_ctrls.bio_edits[i]) }));
        }
    }
    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let inst = HINSTANCE(module.0);
    let Ok(new_pane) = (unsafe { scroll::register_and_create_pane(hwnd, inst) }) else {
        return;
    };
    let work = work_area_for_point(suggested.left, suggested.top);
    let (outer_w, default_h, min_outer_h, max_outer_h) = outer_bounds(new_dpi, work);
    let suggested_h = suggested.bottom.saturating_sub(suggested.top);
    let target_h = if suggested_h >= min_outer_h {
        suggested_h.min(max_outer_h)
    } else {
        default_h
    };
    let next_fonts = UiFonts::new(new_dpi);
    // SAFETY: 先构建新控件树并在下方先存入 `DEBUG_WIN`，避免旧 `ctrls` 处于已销毁悬空窗口期。
    let new_ctrls = unsafe { layout::build_controls(hwnd, new_pane, inst, &next_fonts, new_dpi) };
    let mut next_fonts = Some(next_fonts);
    let swapped = DEBUG_WIN
        .try_with(|slot| {
            let mut g = slot.try_borrow_mut().ok()?;
            let w = g.as_mut()?;
            let nf = next_fonts.take()?;
            w.dpi = new_dpi;
            w.ctrls = new_ctrls;
            w.focused_id = 0;
            w.outer_w = outer_w;
            w.min_outer_h = min_outer_h;
            w.max_outer_h = max_outer_h;
            w.scroll = crate::ui::scroll_pane::ScrollState::default();
            w.pane_cache = None;
            w.dirty = prev_dirty;
            w.bio_dirty = prev_bio_dirty;
            w.last_feedback_seq = None;
            w.last_log_seq = None;
            Some(std::mem::replace(&mut w.fonts, nf))
        })
        .ok()
        .flatten();
    let Some(old_fonts) = swapped else {
        // SAFETY: 提交失败，先销毁未挂接的新子控件再释放 `next_fonts`。
        unsafe { destroy_top_ctrls(&new_ctrls) };
        drop(next_fonts);
        return;
    };
    // SAFETY: `w.ctrls` 与 `w.fonts` 已切换，此时先销毁旧子控件再释放 `old_fonts`。
    unsafe { destroy_top_ctrls(&old_ctrls) };
    drop(old_fonts);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            outer_w,
            target_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        apply_window_chrome(hwnd);
        scroll::init_layout(hwnd, &new_ctrls, new_dpi);
        let new_max = scroll::max_scroll(new_pane, new_dpi);
        scroll::set_scroll_pos(new_pane, (ratio * new_max as f32).round() as i32);
        if let Some(snap) = prev_snap.as_ref() {
            let clean = [false; NUM_EDITS];
            let clean_bio = [false; NUM_BIO_EDITS];
            layout::sync_controls(
                &new_ctrls,
                snap,
                &clean,
                &clean_bio,
                HWND::default(),
                true,
                true,
            );
        }
        for (i, text) in dirty_texts {
            let h = if i < NUM_DIRECT {
                new_ctrls.direct_edits[i]
            } else {
                new_ctrls.ov_edits[i - NUM_DIRECT]
            };
            layout::set_text_guarded(h, &text);
        }
        for (i, text) in dirty_bio_texts {
            layout::set_text_guarded(new_ctrls.bio_edits[i], &text);
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
        let _ = InvalidateRect(Some(new_pane), None, false);
    }
}

pub(super) fn create_window() -> io::Result<DebugWindow> {
    init_common_controls();
    let class = to_wide(DEBUG_CLASS);
    let title = to_wide("VooCat 实时数值调试");
    let (dpi, work) = cursor_dpi_and_work();
    let (outer_w, outer_h, min_outer_h, max_outer_h) = outer_bounds(dpi, work);
    let x = (work.right - outer_w - scale_dpi(20, dpi)).max(work.left);
    let y = (work.top + scale_dpi(32, dpi)).min((work.bottom - outer_h).max(work.top));
    // SAFETY: 窗口类与字体在失败路径上成对释放，句柄仅在主 UI 线程使用。
    unsafe {
        let inst = HINSTANCE(GetModuleHandleW(None).map_err(to_io)?.0);
        crate::register_window_class(
            PCWSTR(class.as_ptr()),
            inst,
            WNDCLASS_STYLES(0),
            Some(handlers::wndproc),
            HBRUSH::default(),
        )?;
        let hwnd = CreateWindowExW(
            DEBUG_EX_STYLE,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            DEBUG_STYLE,
            x,
            y,
            outer_w,
            outer_h,
            None,
            None,
            Some(inst),
            None,
        )
        .map_err(to_io)?;
        apply_window_chrome(hwnd);
        crate::settings_dialog::apply_app_icon(hwnd, inst);

        let scroll_pane = scroll::register_and_create_pane(hwnd, inst).inspect_err(|_| {
            let _ = DestroyWindow(hwnd);
        })?;
        let fonts = UiFonts::new(dpi);
        let brushes = UiBrushes::new();
        let ctrls = layout::build_controls(hwnd, scroll_pane, inst, &fonts, dpi);
        scroll::init_layout(hwnd, &ctrls, dpi);
        Ok(DebugWindow {
            hwnd,
            fonts,
            brushes,
            focused_id: 0,
            ctrls,
            visible: true,
            dirty: [false; NUM_EDITS],
            bio_dirty: [false; NUM_BIO_EDITS],
            snapshot: None,
            last_feedback_seq: None,
            last_log_seq: None,
            dpi,
            outer_w,
            min_outer_h,
            max_outer_h,
            scroll: crate::ui::scroll_pane::ScrollState::default(),
            pane_cache: None,
        })
    }
}
