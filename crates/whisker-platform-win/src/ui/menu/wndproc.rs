//! 自绘分层弹出菜单窗口过程：处理一级与二级子菜单悬停点击、左右键展开/收起、失焦收起与系统主题热切。

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, WA_INACTIVE, WM_ACTIVATE, WM_CANCELMODE, WM_CAPTURECHANGED, WM_KEYDOWN,
    WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETTINGCHANGE,
};

use super::{refresh_appearance, state::MenuState, theme, with_menu};

pub(super) unsafe extern "system" fn menu_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(|| unsafe { menu_wndproc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

fn screen_pos(m: &MenuState, lparam: LPARAM) -> (i32, i32) {
    let px = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
    (m.win_x.saturating_add(px), m.win_y.saturating_add(py))
}

fn sub_local(m: &MenuState, sx: i32, sy: i32) -> Option<(f32, f32)> {
    let sub = m.active_sub.as_ref()?;
    let lx = (sx - sub.win_x) as f32 / m.scale;
    let ly = (sy - sub.win_y) as f32 / m.scale;
    sub.layout.panel.contains(lx, ly).then_some((lx, ly))
}

unsafe fn menu_wndproc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let is_root = with_menu(|m| m.hwnd == hwnd).unwrap_or(false);
    if !is_root {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    match msg {
        WM_MOUSEMOVE => {
            with_menu(|m| {
                let (sx, sy) = screen_pos(m, lparam);
                if let Some((slx, sly)) = sub_local(m, sx, sy) {
                    if let Some(sub) = m.active_sub.as_mut() {
                        let hit = sub.layout.hit_test(slx, sly);
                        if hit != sub.hovered {
                            sub.hovered = hit;
                            sub.needs_redraw = true;
                        }
                        if m.hovered != Some(sub.parent_idx) {
                            m.hovered = Some(sub.parent_idx);
                            m.needs_redraw = true;
                        }
                    }
                    return;
                }
                let lx = (sx - m.win_x) as f32 / m.scale;
                let ly = (sy - m.win_y) as f32 / m.scale;
                if m.layout.panel.contains(lx, ly) {
                    let hit = m.layout.hit_test(lx, ly);
                    if let Some(sub) = m.active_sub.as_mut()
                        && sub.hovered.is_some()
                    {
                        sub.hovered = None;
                        sub.needs_redraw = true;
                    }
                    if hit != m.hovered {
                        m.hovered = hit;
                        m.needs_redraw = true;
                    }
                    if let Some(idx) = hit {
                        if m.submenus.get(idx).is_some_and(Option::is_some) {
                            m.pending_sub = Some(Some((idx, false)));
                        } else if m.active_sub.is_some() {
                            m.pending_sub = Some(None);
                        }
                    }
                } else if let Some(sub) = m.active_sub.as_mut() {
                    if sub.hovered.is_some() {
                        sub.hovered = None;
                        sub.needs_redraw = true;
                    }
                } else if m.hovered.is_some() {
                    m.hovered = None;
                    m.needs_redraw = true;
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            with_menu(|m| {
                let (sx, sy) = screen_pos(m, lparam);
                if let Some((slx, sly)) = sub_local(m, sx, sy) {
                    if msg == WM_MBUTTONDOWN {
                        return;
                    }
                    if let Some(sub) = m.active_sub.as_mut() {
                        let hit = sub.layout.hit_test(slx, sly);
                        if hit.is_some() {
                            sub.hovered = hit;
                            sub.pressed = hit;
                            sub.needs_redraw = true;
                        }
                    }
                    return;
                }
                let lx = (sx - m.win_x) as f32 / m.scale;
                let ly = (sy - m.win_y) as f32 / m.scale;
                if !m.layout.panel.contains(lx, ly) {
                    m.done = true;
                    return;
                }
                if msg == WM_MBUTTONDOWN {
                    return;
                }
                let hit = m.layout.hit_test(lx, ly);
                if let Some(idx) = hit {
                    m.hovered = Some(idx);
                    if m.submenus.get(idx).is_some_and(Option::is_some) {
                        m.pending_sub = Some(Some((idx, false)));
                    } else {
                        m.pressed = Some(idx);
                    }
                    m.needs_redraw = true;
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            with_menu(|m| {
                let (sx, sy) = screen_pos(m, lparam);
                if let Some((slx, sly)) = sub_local(m, sx, sy)
                    && let Some(sub) = m.active_sub.as_mut()
                {
                    let hit = sub.layout.hit_test(slx, sly);
                    if let Some(pressed) = sub.pressed.take() {
                        if hit == Some(pressed) {
                            let raw = m
                                .submenus
                                .get(sub.parent_idx)
                                .and_then(|c| c.as_ref())
                                .and_then(|c| c.get(pressed))
                                .and_then(|it| it.raw_index);
                            if raw.is_some() {
                                m.picked = raw;
                                m.done = true;
                                return;
                            }
                        }
                        sub.hovered = hit;
                        sub.needs_redraw = true;
                    }
                    m.pressed = None;
                    return;
                }
                if let Some(sub) = m.active_sub.as_mut()
                    && sub.pressed.take().is_some()
                {
                    sub.needs_redraw = true;
                }
                let lx = (sx - m.win_x) as f32 / m.scale;
                let ly = (sy - m.win_y) as f32 / m.scale;
                let hit = m.layout.hit_test(lx, ly);
                if let Some(pressed) = m.pressed.take() {
                    if hit == Some(pressed)
                        && let Some(raw) = m.items.get(pressed).and_then(|it| it.raw_index)
                    {
                        m.picked = Some(raw);
                        m.done = true;
                    } else {
                        m.hovered = hit;
                        m.needs_redraw = true;
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = (wparam.0 & 0xFFFF) as u16;
            with_menu(|m| {
                if let Some(sub) = m.active_sub.as_mut() {
                    match vk {
                        v if v == VK_ESCAPE.0 || v == VK_LEFT.0 => {
                            m.pending_sub = Some(None);
                        }
                        v if v == VK_RETURN.0 || v == VK_SPACE.0 => {
                            if let Some(idx) = sub.hovered {
                                let raw = m
                                    .submenus
                                    .get(sub.parent_idx)
                                    .and_then(|c| c.as_ref())
                                    .and_then(|c| c.get(idx))
                                    .and_then(|it| it.raw_index);
                                if raw.is_some() {
                                    m.picked = raw;
                                    m.done = true;
                                }
                            }
                        }
                        v if v == VK_DOWN.0 => {
                            sub.hovered = sub.layout.step_enabled(sub.hovered, 1);
                            sub.needs_redraw = true;
                        }
                        v if v == VK_UP.0 => {
                            sub.hovered = sub.layout.step_enabled(sub.hovered, -1);
                            sub.needs_redraw = true;
                        }
                        v if v == VK_HOME.0 => {
                            sub.hovered = sub.layout.first_enabled();
                            sub.needs_redraw = true;
                        }
                        v if v == VK_END.0 => {
                            sub.hovered = sub.layout.last_enabled();
                            sub.needs_redraw = true;
                        }
                        _ => {}
                    }
                    return;
                }
                match vk {
                    v if v == VK_ESCAPE.0 => m.done = true,
                    v if v == VK_RIGHT.0 => {
                        if let Some(idx) = m.hovered
                            && m.submenus.get(idx).is_some_and(Option::is_some)
                        {
                            m.pending_sub = Some(Some((idx, true)));
                        }
                    }
                    v if v == VK_RETURN.0 || v == VK_SPACE.0 => {
                        if let Some(idx) = m.hovered {
                            if m.submenus.get(idx).is_some_and(Option::is_some) {
                                m.pending_sub = Some(Some((idx, true)));
                            } else if let Some(raw) = m.items.get(idx).and_then(|it| it.raw_index) {
                                m.picked = Some(raw);
                                m.done = true;
                            }
                        }
                    }
                    v if v == VK_DOWN.0 => {
                        m.hovered = m.layout.step_enabled(m.hovered, 1);
                        m.needs_redraw = true;
                    }
                    v if v == VK_UP.0 => {
                        m.hovered = m.layout.step_enabled(m.hovered, -1);
                        m.needs_redraw = true;
                    }
                    v if v == VK_HOME.0 => {
                        m.hovered = m.layout.first_enabled();
                        m.needs_redraw = true;
                    }
                    v if v == VK_END.0 => {
                        m.hovered = m.layout.last_enabled();
                        m.needs_redraw = true;
                    }
                    _ => {}
                }
            });
            LRESULT(0)
        }
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            with_menu(|m| {
                if m.armed {
                    m.done = true;
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let next = HWND(lparam.0 as *mut core::ffi::c_void);
            if next != hwnd {
                with_menu(|m| {
                    if m.armed {
                        m.done = true;
                    }
                });
            }
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            let next = HWND(wparam.0 as *mut core::ffi::c_void);
            if next != hwnd {
                with_menu(|m| {
                    if m.armed {
                        m.done = true;
                    }
                });
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE if theme::is_immersive_color_change(lparam) => {
            theme::sync_system_theme();
            refresh_appearance();
            LRESULT(0)
        }
        WM_CANCELMODE => {
            with_menu(|m| m.done = true);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
