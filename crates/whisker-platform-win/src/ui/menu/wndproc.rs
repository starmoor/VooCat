//! 自绘分层弹出菜单窗口过程：处理鼠标悬停点击、键盘导航、失焦收起与系统主题热切。

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_RETURN, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, WA_INACTIVE, WM_ACTIVATE, WM_CANCELMODE, WM_CAPTURECHANGED, WM_KEYDOWN,
    WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETTINGCHANGE,
};

use super::{refresh_appearance, theme, with_menu};

pub(super) unsafe extern "system" fn menu_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(|| unsafe { menu_wndproc_inner(hwnd, msg, wparam, lparam) })
        .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

unsafe fn menu_wndproc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let client_logical = |scale: f32| {
        let px = (lparam.0 & 0xFFFF) as u16 as i16 as f32;
        let py = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
        (px / scale, py / scale)
    };
    match msg {
        WM_MOUSEMOVE => {
            with_menu(|m| {
                let (lx, ly) = client_logical(m.scale);
                let hit = m.layout.hit_test(lx, ly);
                if hit != m.hovered {
                    m.hovered = hit;
                    m.needs_redraw = true;
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            with_menu(|m| {
                let (lx, ly) = client_logical(m.scale);
                if !m.layout.panel.contains(lx, ly) {
                    m.done = true;
                    return;
                }
                if msg == WM_MBUTTONDOWN {
                    return;
                }
                let hit = m.layout.hit_test(lx, ly);
                if hit.is_some() {
                    m.hovered = hit;
                    m.pressed = hit;
                    m.needs_redraw = true;
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            with_menu(|m| {
                let (lx, ly) = client_logical(m.scale);
                let hit = m.layout.hit_test(lx, ly);
                if let Some(pressed) = m.pressed.take() {
                    if hit == Some(pressed) {
                        m.picked = Some(pressed);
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
            with_menu(|m| match vk {
                v if v == VK_ESCAPE.0 => m.done = true,
                v if v == VK_RETURN.0 || v == VK_SPACE.0 => {
                    if let Some(idx) = m.hovered {
                        m.picked = Some(idx);
                        m.done = true;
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
