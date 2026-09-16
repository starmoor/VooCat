//! 可见顶层窗口的快照：矩形、标题、所属程序、是否最小化。给“躲到窗口后面探头”“沿窗口边走”这类行为用。
//! 不用的时候不采，采一次枚举一遍。

use std::io;

use whisker_core::geom::Rect;
use whisker_platform::info::RawWindow;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetShellWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

use crate::{focus, to_io, window};

/// 枚举当前桌面上看得见、有标题、不是工具窗口的顶层窗口。
/// 顺序事实上是从上到下，但文档没承诺这一条，未实测，别拿它当硬保证。
pub fn visible() -> io::Result<Vec<RawWindow>> {
    let mut out: Vec<RawWindow> = Vec::new();
    // SAFETY: 回调只访问栈上的 out 与只读的窗口属性。
    // 回调从不返回 FALSE，所以失败就是整次枚举失败，把错误交出去，不交一张残缺的名册。
    unsafe {
        EnumWindows(
            Some(enum_proc),
            LPARAM(&mut out as *mut Vec<RawWindow> as isize),
        )
    }
    .map_err(to_io)?;
    Ok(out)
}

unsafe extern "system" fn enum_proc(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: data 指向 visible 的栈变量，枚举期间一直活着。
    unsafe {
        let listed = &mut *(data.0 as *mut Vec<RawWindow>);
        // 自己的宠物窗口与桌面本身不进快照。桌面看得见、有标题、盖满整块屏，下面几条过滤都拦不住它，
        // 混进去会被当成全屏程序。这是按窗口属性推断的，未实测。
        if IsWindowVisible(hwnd).as_bool()
            && !window::is_pet_window(hwnd)
            && hwnd != GetShellWindow()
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
                    // 最小化的窗口矩形一般落在屏幕外，位置不可信，未实测。认这个标记，别认矩形。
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
