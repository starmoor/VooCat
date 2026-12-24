//! Windows 平台实现：窗口与消息泵、显示器、光标、控制管道、截屏、会话、内存、时区。
//! 非 Windows 目标上整个 crate 为空，靠 cfg 隔离。
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
#![cfg(windows)]

mod audio;
mod autostart;
mod bubble_window;
mod capture;
pub mod cat_attributes_dialog;
mod chat_input;
pub(crate) mod compat;
mod debug_window;
mod desktop;
mod focus;
mod hooks;
mod idle;
mod input;
mod locks;
mod memory;
mod monitors;
mod onboard_input;
pub mod pet_profile_dialog;
mod pipe;
mod platform;
pub mod pomodoro_mini_window;
mod security;
mod session;
mod settings_dialog;
pub mod sticky_notes_window;
mod timezone;
mod tray;
mod ui;
pub mod window;

pub use capture::capture_region;
pub use monitors::monitors;
pub use pipe::{pipe_name, request};
pub use platform::WinPlatform;

/// windows crate 的错误转成 io::Error。windows 0.101 的 From 实现会拆出 Win32 错误码，
/// io::Error::kind 才认得它；命令行靠 NotFound 判断实例没在跑，包成 other 就丢了退出码 4。
pub(crate) fn to_io(e: windows::core::Error) -> std::io::Error {
    e.into()
}

/// Rust 字符串转成以 0 结尾的 UTF-16，Win32 的宽字符接口都要这个。
pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Win32 `RECT` 转为 `Rect`，宽高做饱和减法防止极端坐标溢出。
pub(crate) fn rect_from_win32(r: windows::Win32::Foundation::RECT) -> whisker_core::geom::Rect {
    whisker_core::geom::Rect::new(
        r.left,
        r.top,
        r.right.saturating_sub(r.left),
        r.bottom.saturating_sub(r.top),
    )
}

/// 读取窗口或控件文本。对跨进程窗口只读系统缓存，不向对方发消息；返回值负或超界时安全钳制。
pub(crate) unsafe fn window_text(hwnd: windows::Win32::Foundation::HWND) -> String {
    if hwnd.is_invalid() {
        return String::new();
    }
    // SAFETY: 调用方保证在允许查询该句柄文本的上下文调用；缓冲区按长度加终止符分配。
    unsafe {
        let len = windows::Win32::UI::WindowsAndMessaging::GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied =
            (windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(hwnd, &mut buf).max(0)
                as usize)
                .min(buf.len());
        String::from_utf16_lossy(&buf[..copied])
    }
}

/// 构造自上而下的 32 位 BGRA `BITMAPINFO`（负高度与 `Frame` 行序一致）。调用方应保证尺寸为正。
pub(crate) fn top_down_bgra_info(
    width: i32,
    height: i32,
) -> windows::Win32::Graphics::Gdi::BITMAPINFO {
    use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER};
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = width;
    bmi.bmiHeader.biHeight = height.saturating_neg();
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB.0;
    bmi
}

/// 注册 Win32 窗口类。已注册（`ERROR_CLASS_ALREADY_EXISTS`）视为成功。
pub(crate) unsafe fn register_window_class(
    class: windows::core::PCWSTR,
    inst: windows::Win32::Foundation::HINSTANCE,
    style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES,
    proc: windows::Win32::UI::WindowsAndMessaging::WNDPROC,
    bg: windows::Win32::Graphics::Gdi::HBRUSH,
) -> std::io::Result<()> {
    use windows::Win32::Foundation::{ERROR_CLASS_ALREADY_EXISTS, GetLastError};
    use windows::Win32::UI::WindowsAndMessaging::{
        IDC_ARROW, LoadCursorW, RegisterClassExW, WNDCLASSEXW,
    };
    // SAFETY: class 与 inst 在调用期间有效。
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style,
            lpfnWndProc: proc,
            hInstance: inst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: bg,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassExW(&wc) != 0 {
            return Ok(());
        }
        let err = GetLastError();
        if err == ERROR_CLASS_ALREADY_EXISTS {
            Ok(())
        } else {
            Err(to_io(windows::core::Error::from(err)))
        }
    }
}

/// 创建 Win32 UI 字体；调用方需在适当时机用 `DeleteObject` 释放。
pub(crate) unsafe fn create_font(
    face: &str,
    height: i32,
    weight: i32,
    out_prec: windows::Win32::Graphics::Gdi::FONT_OUTPUT_PRECISION,
    clip_prec: windows::Win32::Graphics::Gdi::FONT_CLIP_PRECISION,
    quality: windows::Win32::Graphics::Gdi::FONT_QUALITY,
    pitch: u32,
) -> windows::Win32::Graphics::Gdi::HFONT {
    use windows::Win32::Graphics::Gdi::{CreateFontW, DEFAULT_CHARSET};
    let wide = to_wide(face);
    // SAFETY: wide 为以 0 结尾的 UTF-16 字体名。
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            out_prec,
            clip_prec,
            quality,
            pitch,
            windows::core::PCWSTR(wide.as_ptr()),
        )
    }
}

/// 创建子控件并应用指定字体（字体句柄有效时）。
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn create_child_control(
    parent: windows::Win32::Foundation::HWND,
    inst: windows::Win32::Foundation::HINSTANCE,
    font: windows::Win32::Graphics::Gdi::HFONT,
    class: &str,
    text: &str,
    style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: isize,
) -> windows::Win32::Foundation::HWND {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, HMENU, SendMessageW, WINDOW_EX_STYLE, WM_SETFONT,
    };
    let wc = to_wide(class);
    let wt = to_wide(text);
    // SAFETY: parent 与 inst 在当前 UI 线程有效，字符串以 0 结尾。
    let ctrl = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            windows::core::PCWSTR(wc.as_ptr()),
            windows::core::PCWSTR(wt.as_ptr()),
            style,
            x,
            y,
            w,
            h,
            Some(parent),
            Some(HMENU(id as *mut core::ffi::c_void)),
            Some(inst),
            None,
        )
        .unwrap_or_default()
    };
    if !ctrl.is_invalid() && !font.is_invalid() {
        unsafe {
            SendMessageW(
                ctrl,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
        }
    }
    ctrl
}
