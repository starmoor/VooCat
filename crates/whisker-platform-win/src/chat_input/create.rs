//! 快捷聊天栏原生窗口与子控件创建：注册类、应用真圆角、挂载历史翻阅子类并截取背后毛玻璃背板。

use std::io;

use whisker_core::geom::Point;
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CS_HREDRAW, CS_VREDRAW, CallWindowProcW, CreateWindowExW, DefWindowProcW,
    ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC, GetWindowLongPtrW, IDOK, SendMessageW,
    SetWindowLongPtrW, SetWindowTextW, WINDOW_STYLE, WM_KEYDOWN, WM_KILLFOCUS, WM_NCDESTROY,
    WNDPROC, WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::{
    to_io, to_wide,
    ui::{
        ChildSpec, UiFonts, acrylic_child, dpi_for_point, init_common_controls,
        outer_size_for_client, set_cue_banner, spawn_child, theme,
        widgets::{self, WidgetKind},
    },
};

use super::{
    CHAT_INPUT, CLIENT_H, CLIENT_W, ChatInputBrush, ChatWindow, ID_CHAT_EDIT, Rect2, SEND_BTN,
    WIN_EX_STYLE, WIN_STYLE, apply_chat_round_region, place_near_anchor, state, view,
};

const CLASS_NAME: PCWSTR = w!("VooCatQuickChatWindow");
const EM_SETLIMITTEXT: u32 = 0x00C5;
const EM_SETSEL: u32 = 0x00B1;
const WM_IME_STARTCOMPOSITION: u32 = 0x010D;
const WM_IME_ENDCOMPOSITION: u32 = 0x010E;
const MAX_INPUT_CHARS: usize = 500;

struct EditHistoryState {
    prev_proc: WNDPROC,
    ime_composing: bool,
}

unsafe fn attach_edit_history_subclass(edit: HWND) {
    if edit.is_invalid() {
        return;
    }
    let target = edit_history_proc as *const () as isize;
    // SAFETY: 仅在同一 UI 线程为新建单行输入框挂载一次子类过程。
    unsafe {
        if GetWindowLongPtrW(edit, GWLP_WNDPROC) == target {
            return;
        }
        let ptr = Box::into_raw(Box::new(EditHistoryState {
            prev_proc: None,
            ime_composing: false,
        }));
        SetWindowLongPtrW(edit, GWLP_USERDATA, ptr as isize);
        let prev = SetWindowLongPtrW(edit, GWLP_WNDPROC, target);
        (*ptr).prev_proc = std::mem::transmute::<isize, WNDPROC>(prev);
    }
}

unsafe extern "system" fn edit_history_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        edit_history_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or(LRESULT(0))
}

unsafe fn edit_history_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if msg == WM_NCDESTROY {
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        let boxed = unsafe { Box::from_raw(raw as *mut EditHistoryState) };
        return unsafe {
            if boxed.prev_proc.is_some() {
                CallWindowProcW(boxed.prev_proc, hwnd, msg, wparam, lparam)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        };
    }
    let (prev, composing) = unsafe {
        let st = &mut *(raw as *mut EditHistoryState);
        match msg {
            WM_IME_STARTCOMPOSITION => st.ime_composing = true,
            WM_IME_ENDCOMPOSITION | WM_KILLFOCUS => st.ime_composing = false,
            _ => {}
        }
        (st.prev_proc, st.ime_composing)
    };
    if msg == WM_KEYDOWN && !composing {
        let vk = wparam.0 as u16;
        if vk == VK_UP.0 || vk == VK_DOWN.0 {
            let cur = unsafe { crate::window_text(hwnd) };
            if let Some(next) = state::step_history(vk == VK_UP.0, &cur) {
                let wide = to_wide(&next);
                let end = wide.len().saturating_sub(1);
                unsafe {
                    let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
                    SendMessageW(
                        hwnd,
                        EM_SETSEL,
                        Some(WPARAM(end)),
                        Some(LPARAM(end as isize)),
                    );
                }
            }
            return LRESULT(0);
        }
    }
    unsafe {
        if prev.is_some() {
            CallWindowProcW(prev, hwnd, msg, wparam, lparam)
        } else {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

/// 创建 80% 磨砂真圆角快捷聊天栏窗口及输入框、发送按钮子控件。
pub(super) fn create_window(
    anchor: Point,
    hint: &str,
    previous_fg: windows::Win32::Foundation::HWND,
) -> io::Result<ChatWindow> {
    init_common_controls();
    let dpi = dpi_for_point(anchor.x, anchor.y);
    let (ow, oh) = outer_size_for_client(CLIENT_W, CLIENT_H, WIN_STYLE, WIN_EX_STYLE, dpi);
    let (x, y) = place_near_anchor(anchor, ow, oh, dpi);
    let title_w = to_wide("聊一句");
    // SAFETY: 全部 Win32 窗口与子控件均在当前 UI 线程创建。
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).map_err(to_io)?.into();
        crate::register_window_class(
            CLASS_NAME,
            hinst,
            CS_HREDRAW | CS_VREDRAW,
            Some(view::wnd_proc),
            HBRUSH::default(),
        )?;
        let hwnd = CreateWindowExW(
            WIN_EX_STYLE,
            CLASS_NAME,
            PCWSTR(title_w.as_ptr()),
            WIN_STYLE,
            x,
            y,
            ow,
            oh,
            None,
            None,
            Some(hinst),
            None,
        )
        .map_err(to_io)?;
        let acrylic = theme::apply_window_acrylic(hwnd);
        let backdrop = if acrylic {
            None
        } else {
            apply_chat_round_region(hwnd, ow, oh, dpi);
            theme::capture_blurred_backdrop(hwnd, dpi)
        };
        let (fonts, input_brush) = (UiFonts::new(dpi), ChatInputBrush::new());
        let make = |class, text, style, r: Rect2, font, id| {
            spawn_child(
                hwnd,
                hinst,
                font,
                dpi,
                &ChildSpec {
                    class,
                    text,
                    style: WINDOW_STYLE(style),
                    x: r.0,
                    y: r.1,
                    w: r.2,
                    h: r.3,
                    id,
                },
            )
        };
        let edit = make(
            "EDIT",
            "",
            WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
            CHAT_INPUT.edit_inner(),
            fonts.body,
            ID_CHAT_EDIT,
        );
        set_cue_banner(edit, "跟猫说点什么…");
        SendMessageW(
            edit,
            EM_SETLIMITTEXT,
            Some(WPARAM(MAX_INPUT_CHARS)),
            Some(LPARAM(0)),
        );
        attach_edit_history_subclass(edit);
        if acrylic {
            acrylic_child::attach_acrylic_opaque(edit);
        }
        let send_btn = make(
            "BUTTON",
            "发送",
            WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32,
            SEND_BTN,
            fonts.semibold,
            IDOK.0,
        );
        widgets::attach_widget(
            send_btn,
            WidgetKind::FrostedPush {
                kind: ButtonKind::Primary,
            },
            false,
        );
        theme::apply_tree_control_themes(hwnd);
        Ok(ChatWindow {
            hwnd,
            dpi,
            fonts,
            input_brush,
            acrylic,
            backdrop,
            last_frame: None,
            capturing_backdrop: false,
            previous_fg,
            edit,
            send_btn,
            focused: false,
            busy: false,
            last_hint: hint.to_string(),
        })
    }
}
