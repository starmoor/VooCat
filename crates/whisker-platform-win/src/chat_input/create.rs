//! 快捷聊天栏原生窗口与子控件创建：注册类、应用真圆角并截取背后毛玻璃背板。

use std::io;

use whisker_core::geom::Point;
use whisker_render::ui::controls::ButtonKind;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, ES_AUTOHSCROLL, IDOK, SendMessageW,
    WINDOW_STYLE, WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use crate::{
    to_io, to_wide,
    ui::{
        ChildSpec, UiFonts, apply_window_chrome, dpi_for_point, init_common_controls,
        outer_size_for_client, set_cue_banner, spawn_child, theme,
        widgets::{self, WidgetKind},
    },
};

use super::{
    CHAT_INPUT, CLIENT_H, CLIENT_W, ChatInputBrush, ChatWindow, ID_CHAT_EDIT, Rect2, SEND_BTN,
    WIN_EX_STYLE, WIN_STYLE, apply_chat_round_region, place_near_anchor, view,
};

const CLASS_NAME: PCWSTR = w!("VooCatQuickChatWindow");
const EM_SETLIMITTEXT: u32 = 0x00C5;
const MAX_INPUT_CHARS: usize = 500;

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
        apply_window_chrome(hwnd);
        apply_chat_round_region(hwnd, ow, oh, dpi);
        let backdrop = theme::capture_blurred_backdrop(hwnd, dpi);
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
