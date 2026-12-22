//! 设置面板的自绘背景（含左侧导航边栏）、焦点环更新、点击切换分页/聚焦输入框与 `WM_DPICHANGED` 重排逻辑。

use whisker_render::ui::{PanelSurface, controls::render_panel_bg};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetDlgItem, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
};

use crate::ui::{UiFonts, dpi_scale, invalidate_logical, outer_size_for_client, scale_dpi, theme};

use super::super::controls::{
    FontHandles, INPUT_FRAMES, apply_layout, input_frame_for_mode, page_cards, page_dividers,
    sync_page_visibility, visible_input_frame,
};
use super::super::sidebar::{SIDEBAR_W, hit_test, paint_frame_and_sidebar};
use super::super::{CLIENT_H, CLIENT_W, WIN_EX_STYLE, WIN_STYLE, with_active};

pub(super) unsafe fn paint_dialog(hwnd: HWND) {
    let Some((dpi, active_page, hovered_page, focused_id, rem_mode, fonts, acrylic)) =
        with_active(|s| {
            (
                s.dpi,
                s.active_page,
                s.hovered_page,
                s.focused_id,
                s.rem_mode,
                FontHandles {
                    body: s.fonts.body,
                    semibold: s.fonts.semibold,
                    section: s.fonts.section,
                    caption: s.fonts.caption,
                },
                s.acrylic_enabled,
            )
        })
    else {
        return;
    };
    let inputs: Vec<_> = INPUT_FRAMES
        .iter()
        .filter(|&&(id, _, owner)| visible_input_frame(id, owner, active_page, rem_mode))
        .map(|&(id, r, _)| input_frame_for_mode(id, r, rem_mode).to_input(focused_id == id))
        .collect();
    let t = theme::current();
    let surface = PanelSurface {
        bg: t.window_bg,
        cards: page_cards(active_page),
        dividers: page_dividers(active_page),
        inputs: &inputs,
    };
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc = RECT::default();
    if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
        let (pw, ph) = (
            rc.right.saturating_sub(rc.left).max(0) as u32,
            rc.bottom.saturating_sub(rc.top).max(0) as u32,
        );
        if let Some(mut frame) = render_panel_bg(pw, ph, dpi_scale(dpi), t, &surface) {
            if active_page == super::super::controls::PAGE_FOCUS_REM {
                overlay_focus_rem_skeleton(
                    hdc,
                    hwnd,
                    &mut frame,
                    dpi,
                    t,
                    active_page,
                    hovered_page,
                    acrylic,
                    fonts,
                );
            } else {
                unsafe {
                    paint_frame_and_sidebar(
                        hdc,
                        hwnd,
                        &mut frame,
                        dpi,
                        t,
                        active_page,
                        hovered_page,
                        acrylic,
                        fonts,
                    );
                }
            }
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

/// 在第 6 页「专注与提醒」空骨架卡片中渲染胶囊预设组、星期多选胶囊与卡片行列表样例，并在不透明右侧区域绘制 ClearType 文字。
#[allow(clippy::too_many_arguments)]
fn overlay_focus_rem_skeleton(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    hwnd: HWND,
    frame: &mut whisker_render::frame::Frame,
    dpi: i32,
    t: &whisker_render::ui::Theme,
    active_page: usize,
    hovered_page: Option<usize>,
    acrylic: bool,
    fonts: FontHandles,
) {
    use crate::ui::{
        card_list::{CardHit, CardItem, CardListSpec, CardListState, render_card_list},
        pill_group::{PillGroupSpec, PillMode, hit_test as pill_hit_test, render_pill_group},
        widgets::composite_premul_over,
    };
    use whisker_render::{
        canvas::Canvas,
        ui::{UiRect, colorref},
    };
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Gdi::{
        DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DrawTextW,
        HGDIOBJ, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
    };

    let scale = dpi_scale(dpi);
    let Some(mut cv) = Canvas::new_pixels(frame.width, frame.height, scale) else {
        return;
    };
    let pill_spec = PillGroupSpec {
        rect: UiRect::new(212.0, 120.0, 320.0, 28.0),
        gap: 8.0,
        radius: 14.0,
    };
    let mut mode = PillMode::Single(0);
    let _ = mode.toggle(0);
    let _ = pill_hit_test(&pill_spec, 4, 220.0, 130.0);
    let preset_rects = render_pill_group(
        &mut cv,
        &pill_spec,
        &["25/5", "50/10", "15/3", "自定义"],
        &mode,
        None,
        t,
    );

    let week_spec = PillGroupSpec {
        rect: UiRect::new(436.0, 220.0, 308.0, 26.0),
        gap: 6.0,
        radius: 13.0,
    };
    let mut week_mode = PillMode::Multi(vec![true, true, true, true, true, false, false]);
    let _ = week_mode.toggle(0);
    let _ = week_mode.toggle(0);
    let week_rects = render_pill_group(
        &mut cv,
        &week_spec,
        &["一", "二", "三", "四", "五", "六", "日"],
        &week_mode,
        None,
        t,
    );

    let list_spec = CardListSpec {
        rect: UiRect::new(212.0, 256.0, 532.0, 56.0),
        row_h: 52.0,
        gap: 8.0,
        radius: 10.0,
    };
    let items = [CardItem {
        title: "示例 · 起身喝杯温水".to_string(),
        subtitle: "每 45 分钟 · 09:00-18:00".to_string(),
        toggle_on: Some(true),
        action_label: Some("编辑".to_string()),
    }];
    let mut list_state = CardListState {
        selected: None,
        hovered: Some(CardHit::Body(0)),
        scroll_y: 0.0,
    };
    list_state.clamp_scroll(&list_spec, items.len());
    let _ = list_state.hit_test(&list_spec, &items, 230.0, 270.0);
    let row_texts = render_card_list(&mut cv, &list_spec, &items, &list_state, t);

    let overlay = cv.into_frame();
    composite_premul_over(frame, &overlay);

    unsafe {
        paint_frame_and_sidebar(
            hdc,
            hwnd,
            frame,
            dpi,
            t,
            active_page,
            hovered_page,
            acrylic,
            fonts,
        );
        let _ = SetBkMode(hdc, TRANSPARENT);
    }
    let to_rect = |r: UiRect| RECT {
        left: scale_dpi(r.x.round() as i32, dpi),
        top: scale_dpi(r.y.round() as i32, dpi),
        right: scale_dpi(r.right().round() as i32, dpi),
        bottom: scale_dpi(r.bottom().round() as i32, dpi),
    };
    let draw_text = |r: UiRect, font, fg, text: &str, flags| {
        let mut rc = to_rect(r);
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let old = SelectObject(hdc, HGDIOBJ(font));
            SetTextColor(hdc, COLORREF(colorref(fg)));
            let _ = DrawTextW(hdc, &mut wide, &mut rc, flags);
            if !old.is_invalid() {
                SelectObject(hdc, old);
            }
        }
    };
    let center_flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
    let left_flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    for p in preset_rects.into_iter().chain(week_rects) {
        let _ = p.index;
        let fg = if p.selected {
            t.text_on_accent
        } else {
            t.text_primary
        };
        let font = if p.selected {
            fonts.semibold.0
        } else {
            fonts.body.0
        };
        draw_text(p.rect, font, fg, p.label, center_flags);
    }
    for row in row_texts {
        if let Some(item) = items.get(row.index) {
            draw_text(
                row.title_rect,
                fonts.body.0,
                t.text_primary,
                &item.title,
                left_flags,
            );
            draw_text(
                row.subtitle_rect,
                fonts.caption.0,
                t.text_secondary,
                &item.subtitle,
                left_flags,
            );
            if let (Some(ar), Some(act)) = (row.action_rect, item.action_label.as_deref()) {
                draw_text(ar, fonts.caption.0, t.text_primary, act, center_flags);
            }
        }
    }
}

pub(super) unsafe fn handle_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let new_dpi = (wparam.0 & 0xFFFF).max(96) as i32;
    let suggested = unsafe { *(lparam.0 as *const RECT) };
    let next_fonts = UiFonts::new(new_dpi);
    let handles = FontHandles {
        body: next_fonts.body,
        semibold: next_fonts.semibold,
        section: next_fonts.section,
        caption: next_fonts.caption,
    };
    let Some((old_fonts, rem_mode)) = with_active(|s| {
        s.dpi = new_dpi;
        (std::mem::replace(&mut s.fonts, next_fonts), s.rem_mode)
    }) else {
        return;
    };
    // SAFETY: 新字体已存入 `DialogState`，所有子控件切换完成后再释放 `old_fonts`。
    unsafe { apply_layout(hwnd, new_dpi, handles, rem_mode) };
    drop(old_fonts);
    let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, new_dpi);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            ow,
            oh,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let acrylic = theme::apply_sidebar_acrylic(hwnd, scale_dpi(SIDEBAR_W, new_dpi));
        with_active(|s| s.acrylic_enabled = acrylic);
        theme::apply_tree_control_themes(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

pub(super) fn update_focus_ring(hwnd: HWND, id: i32, gained: bool) {
    let changed = with_active(|s| {
        let prev = s.focused_id;
        let next = if gained {
            id
        } else if prev == id {
            0
        } else {
            prev
        };
        s.focused_id = next;
        (prev != next).then_some((s.dpi, s.active_page, s.rem_mode, prev, next))
    })
    .flatten();
    if let Some((dpi, active_page, rem_mode, prev, next)) = changed {
        for target in [prev, next] {
            if let Some(&(_, base_r, owner)) =
                INPUT_FRAMES.iter().find(|&&(fid, _, _)| fid == target)
                && visible_input_frame(target, owner, active_page, rem_mode)
            {
                let r = input_frame_for_mode(target, base_r, rem_mode);
                unsafe { invalidate_logical(hwnd, dpi, r.x - 4, r.y - 4, r.w + 8, r.h + 8) };
            }
        }
    }
}

pub(super) unsafe fn handle_sidebar_hover(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let changed = with_active(|s| {
        let next = hit_test(px, py, s.dpi);
        if s.hovered_page != next {
            s.hovered_page = next;
            Some((s.dpi, next.is_some()))
        } else {
            None
        }
    })
    .flatten();
    if let Some((dpi, need_track)) = changed {
        if need_track {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
        }
        unsafe { invalidate_logical(hwnd, dpi, 0, 0, SIDEBAR_W, CLIENT_H) };
    }
}

pub(super) unsafe fn handle_sidebar_leave(hwnd: HWND) {
    let changed = with_active(|s| {
        if s.hovered_page.take().is_some() {
            Some(s.dpi)
        } else {
            None
        }
    })
    .flatten();
    if let Some(dpi) = changed {
        unsafe { invalidate_logical(hwnd, dpi, 0, 0, SIDEBAR_W, CLIENT_H) };
    }
}

pub(super) unsafe fn handle_left_click(hwnd: HWND, lparam: LPARAM) {
    let px = (lparam.0 & 0xFFFF) as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let switch = with_active(|s| {
        let target = hit_test(px, py, s.dpi)?;
        if target != s.active_page {
            s.active_page = target;
            s.focused_id = 0;
            Some((target, s.rem_mode))
        } else {
            None
        }
    })
    .flatten();
    if let Some((page, rem_mode)) = switch {
        unsafe { sync_page_visibility(hwnd, page, rem_mode) };
        return;
    }

    let Some((dpi, active_page, rem_mode)) = with_active(|s| (s.dpi, s.active_page, s.rem_mode))
    else {
        return;
    };
    for &(id, base_r, owner) in &INPUT_FRAMES {
        if !visible_input_frame(id, owner, active_page, rem_mode) {
            continue;
        }
        let r = input_frame_for_mode(id, base_r, rem_mode);
        if px >= scale_dpi(r.x, dpi)
            && px < scale_dpi(r.x + r.w, dpi)
            && py >= scale_dpi(r.y, dpi)
            && py < scale_dpi(r.y + r.h, dpi)
            && let Ok(ctrl) = unsafe { GetDlgItem(Some(hwnd), id) }
        {
            unsafe {
                let _ = SetFocus(Some(ctrl));
            }
            break;
        }
    }
}
