//! 首次开箱输入浮窗的磨砂面板、铭牌透明色键与文字绘制。

use whisker_render::ui::controls::{render_acrylic_call_bg, render_frosted_call_bg};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, FillRect, InvalidateRect, PAINTSTRUCT};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::ui::{
    CompositedLabel, blit_frame, dpi_scale, paint_composited_frame, scale_dpi, segmented, theme,
    widgets,
};

use super::super::call_layout::{
    CALL_CORNER_RADIUS, CALL_INPUT_RADIUS, CALL_SPARK, CALL_TITLE, KEY_INPUT, Rect2, URL_INPUT,
    call_footer, model_row,
};
use super::super::note_layout::{NOTE_AGE_INPUT, NOTE_AGE_UNIT, NOTE_RANGE, NOTE_TITLE};
use super::super::*;
use super::name_edit::draw_canvas_text;

fn to_phys_rect(r: Rect2, dpi: i32) -> RECT {
    RECT {
        left: scale_dpi(r.x, dpi),
        top: scale_dpi(r.y, dpi),
        right: scale_dpi(r.x + r.w, dpi),
        bottom: scale_dpi(r.y + r.h, dpi),
    }
}

pub(super) unsafe fn paint_window(hwnd: HWND) {
    let backdrop_sync = with_window_mut(|w| {
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rc = RECT::default();
        let mut pending_sync = None;
        if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
            match w.kind {
                ActiveKind::Package => {
                    let inputs = [NOTE_AGE_INPUT.to_input(w.focused_id == ID_NOTE_AGE_EDIT)];
                    let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
                    let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
                    let frame_changed = w
                        .last_call_frame
                        .as_ref()
                        .is_none_or(|prev| prev.width != pw || prev.height != ph);
                    let t = theme::current();
                    let (dpi, body_f, semi_f, cap_f) =
                        (w.dpi, w.fonts.body, w.fonts.semibold, w.fonts.caption);
                    if w.acrylic {
                        if let Some(f) = render_acrylic_call_bg(
                            pw,
                            ph,
                            dpi_scale(dpi),
                            t,
                            &inputs,
                            CALL_INPUT_RADIUS,
                        ) {
                            let labels = [
                                CompositedLabel::left(
                                    to_phys_rect(NOTE_TITLE, dpi),
                                    semi_f,
                                    t.text_primary,
                                    "猫星寄来一只小猫",
                                ),
                                CompositedLabel::left(
                                    to_phys_rect(NOTE_RANGE, dpi),
                                    cap_f,
                                    t.text_secondary,
                                    "月龄 2–360",
                                ),
                                CompositedLabel::left(
                                    to_phys_rect(NOTE_AGE_UNIT, dpi),
                                    body_f,
                                    t.text_secondary,
                                    "个月",
                                ),
                            ];
                            if !unsafe { paint_composited_frame(hwnd, hdc, &f, &labels) } {
                                unsafe { blit_frame(hdc, 0, 0, &f) };
                            }
                            if frame_changed {
                                pending_sync = Some((
                                    HWND::default(),
                                    None,
                                    vec![w.note_breed_btn, w.note_shuffle_btn, w.note_confirm_btn],
                                ));
                            }
                            w.last_call_frame = Some(f);
                        }
                    } else {
                        if let Some(f) = render_frosted_call_bg(
                            pw,
                            ph,
                            dpi_scale(dpi),
                            t,
                            &inputs,
                            CALL_CORNER_RADIUS as f32,
                            CALL_INPUT_RADIUS,
                            w.backdrop.as_ref(),
                        ) {
                            unsafe { blit_frame(hdc, 0, 0, &f) };
                            if frame_changed {
                                pending_sync = Some((
                                    HWND::default(),
                                    None,
                                    vec![w.note_breed_btn, w.note_shuffle_btn, w.note_confirm_btn],
                                ));
                            }
                            w.last_call_frame = Some(f);
                        }
                        unsafe {
                            draw_canvas_text(
                                hdc,
                                dpi,
                                NOTE_TITLE,
                                semi_f,
                                t.text_primary,
                                "猫星寄来一只小猫",
                            );
                            draw_canvas_text(
                                hdc,
                                dpi,
                                NOTE_RANGE,
                                cap_f,
                                t.text_secondary,
                                "月龄 2–360",
                            );
                            draw_canvas_text(
                                hdc,
                                dpi,
                                NOTE_AGE_UNIT,
                                body_f,
                                t.text_secondary,
                                "个月",
                            );
                        }
                    }
                }
                ActiveKind::Nameplate => unsafe {
                    // 第三幕整窗填充透明色键，让下层 pet-art 鱼形铭牌与敲击火花无遮挡透出。
                    let _ = FillRect(hdc, &rc, w.key_brush.0);
                },
                ActiveKind::Call => {
                    let mrow = model_row(w.custom);
                    let mut inputs = vec![KEY_INPUT.to_input(w.focused_id == ID_KEY_EDIT)];
                    if w.custom {
                        inputs.push(URL_INPUT.to_input(w.focused_id == ID_URL_EDIT));
                    }
                    inputs.push(mrow.input.to_input(w.focused_id == ID_MODEL_EDIT));
                    let pw = rc.right.saturating_sub(rc.left).max(0) as u32;
                    let ph = rc.bottom.saturating_sub(rc.top).max(0) as u32;
                    let frame_changed = w
                        .last_call_frame
                        .as_ref()
                        .is_none_or(|prev| prev.width != pw || prev.height != ph);
                    let t = theme::current();
                    let (dpi, title_f, cap_f) = (w.dpi, w.title_font.0, w.fonts.caption);
                    let tx = (CALL_SPARK.x as i32).min(KEY_INPUT.x);
                    let tr = Rect2::new(tx, CALL_TITLE.y, KEY_INPUT.w, CALL_TITLE.h);
                    let display_hint = if !w.model_hint.is_empty() {
                        w.model_hint.as_str()
                    } else {
                        w.last_hint.as_str()
                    };
                    if w.acrylic {
                        if let Some(f) = render_acrylic_call_bg(
                            pw,
                            ph,
                            dpi_scale(dpi),
                            t,
                            &inputs,
                            CALL_INPUT_RADIUS,
                        ) {
                            let mut labels = vec![CompositedLabel::left(
                                to_phys_rect(tr, dpi),
                                title_f,
                                t.text_primary,
                                "呼叫喵星",
                            )];
                            if !display_hint.is_empty() {
                                let hr = call_footer(w.custom).hint;
                                labels.push(CompositedLabel::left(
                                    to_phys_rect(hr, dpi),
                                    cap_f,
                                    t.text_secondary,
                                    display_hint,
                                ));
                            }
                            if !unsafe { paint_composited_frame(hwnd, hdc, &f, &labels) } {
                                unsafe { blit_frame(hdc, 0, 0, &f) };
                            }
                            if frame_changed {
                                let mut seg_rc = RECT::default();
                                let seg_slice = if !w.planet_seg.is_invalid()
                                    && unsafe { GetClientRect(w.planet_seg, &mut seg_rc).is_ok() }
                                {
                                    let sw = seg_rc.right.saturating_sub(seg_rc.left).max(0) as u32;
                                    let sh = seg_rc.bottom.saturating_sub(seg_rc.top).max(0) as u32;
                                    unsafe {
                                        widgets::slice_backdrop(hwnd, w.planet_seg, &f, sw, sh)
                                    }
                                } else {
                                    None
                                };
                                pending_sync = Some((
                                    w.planet_seg,
                                    seg_slice,
                                    vec![
                                        w.console_btn,
                                        w.model_pick_btn,
                                        w.model_fetch_btn,
                                        w.keep_btn,
                                        w.skip_btn,
                                        w.call_btn,
                                    ],
                                ));
                            }
                            w.last_call_frame = Some(f);
                        }
                    } else {
                        if let Some(f) = render_frosted_call_bg(
                            pw,
                            ph,
                            dpi_scale(dpi),
                            t,
                            &inputs,
                            CALL_CORNER_RADIUS as f32,
                            CALL_INPUT_RADIUS,
                            w.backdrop.as_ref(),
                        ) {
                            unsafe { blit_frame(hdc, 0, 0, &f) };
                            if frame_changed {
                                let mut seg_rc = RECT::default();
                                let seg_slice = if !w.planet_seg.is_invalid()
                                    && unsafe { GetClientRect(w.planet_seg, &mut seg_rc).is_ok() }
                                {
                                    let sw = seg_rc.right.saturating_sub(seg_rc.left).max(0) as u32;
                                    let sh = seg_rc.bottom.saturating_sub(seg_rc.top).max(0) as u32;
                                    unsafe {
                                        widgets::slice_backdrop(hwnd, w.planet_seg, &f, sw, sh)
                                    }
                                } else {
                                    None
                                };
                                pending_sync = Some((
                                    w.planet_seg,
                                    seg_slice,
                                    vec![
                                        w.console_btn,
                                        w.model_pick_btn,
                                        w.model_fetch_btn,
                                        w.keep_btn,
                                        w.skip_btn,
                                        w.call_btn,
                                    ],
                                ));
                            }
                            w.last_call_frame = Some(f);
                        }
                        unsafe {
                            draw_canvas_text(hdc, dpi, tr, title_f, t.text_primary, "呼叫喵星");
                            if !display_hint.is_empty() {
                                let hr = call_footer(w.custom).hint;
                                draw_canvas_text(
                                    hdc,
                                    dpi,
                                    hr,
                                    cap_f,
                                    t.text_secondary,
                                    display_hint,
                                );
                            }
                        }
                    }
                }
            }
        }
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
        pending_sync
    })
    .flatten();
    if let Some((seg, slice, children)) = backdrop_sync {
        // SAFETY: `EndPaint` 已结束且 `RefCell` 借用已释放；仅当背板帧重建时刷新分段控件切片与磨砂子按钮。
        unsafe {
            if !seg.is_invalid() {
                segmented::set_backdrop(seg, slice);
            }
            for child in children {
                if !child.is_invalid() {
                    let _ = InvalidateRect(Some(child), None, false);
                }
            }
        }
    }
}
