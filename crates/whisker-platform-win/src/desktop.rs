//! 可见顶层窗口的快照：矩形、标题、所属程序、是否最小化。给“躲到窗口后面探头”“沿窗口边走”这类行为用。
//! 不用的时候不采，采一次枚举一遍。

use whisker_core::geom::Rect;
use whisker_platform::info::RawWindow;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

use crate::{focus, window};

/// 枚举当前桌面上看得见、有标题、不是工具窗口的顶层窗口，按层叠顺序从上到下。
pub fn visible() -> Vec<RawWindow> {
    let mut out: Vec<RawWindow> = Vec::new();
    // SAFETY: 回调只访问栈上的 out 与只读的窗口属性。
    unsafe {
        let _ = EnumWindows(
            Some(enum_proc),
            LPARAM(&mut out as *mut Vec<RawWindow> as isize),
        );
    }
    out
}

unsafe extern "system" fn enum_proc(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: data 指向 visible 的栈变量，枚举期间一直活着。
    unsafe {
        let listed = &mut *(data.0 as *mut Vec<RawWindow>);
        // 自己的宠物窗口不进快照。
        if IsWindowVisible(hwnd).as_bool()
            && !window::is_pet_window(hwnd)
            && GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0
            && !is_cloaked(hwnd)
        {
            let mut rect = RECT::default();
            let _ = GetWindowRect(hwnd, &mut rect);
            let width = rect.right.saturating_sub(rect.left);
            let height = rect.bottom.saturating_sub(rect.top);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let title = read_title(hwnd);
            if width > 0 && height > 0 && !title.is_empty() && pid != 0 {
                listed.push(RawWindow {
                    id: hwnd.0 as usize as u64,
                    rect: Rect::new(rect.left, rect.top, width, height),
                    title,
                    exe_path: focus::process_path(pid).unwrap_or_default(),
                    pid,
                    minimized: IsIconic(hwnd).as_bool(),
                });
            }
        }
    }
    BOOL(1)
}

/// 被 DWM 隐藏的窗口，比如最小化到别处的 UWP 应用，看得见的名册里不该有它。
unsafe fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: 只读属性，缓冲区是本栈帧的四个字节。
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4) }
        .is_ok()
        && cloaked != 0
}

unsafe fn read_title(hwnd: HWND) -> String {
    // SAFETY: 缓冲区按标题长度分配。
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
        String::from_utf16_lossy(&buf[..copied])
    }
}
