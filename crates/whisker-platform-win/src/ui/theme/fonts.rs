//! 子控件树字体热替换：按槽位更新标准控件与分段控件的 `HFONT`。

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, SendMessageW, WM_GETFONT, WM_SETFONT,
};
use windows::core::BOOL;

use super::super::{dropdown, segmented};

struct FontSwap {
    old: [HFONT; 4],
    new: [HFONT; 4],
    dpi: i32,
}

/// 将子控件树中引用 `old` 槽位的 `HFONT` 替换为对应 `new` 槽位（调用方须在之后再释放旧 `UiFonts`）。
pub(crate) unsafe fn apply_fonts_to_tree(root: HWND, old: [HFONT; 4], new: [HFONT; 4], dpi: i32) {
    if root.is_invalid() {
        return;
    }
    let swap = FontSwap { old, new, dpi };
    let ptr = (&swap as *const FontSwap) as isize;
    // SAFETY: 回调捕获 panic，且 `swap` 在同步枚举期间保持有效。
    unsafe {
        let _ = EnumChildWindows(Some(root), Some(apply_font_cb), LPARAM(ptr));
    }
}

fn matches_ascii_class(buf: &[u16], class_name: &str) -> bool {
    buf.len() == class_name.len()
        && buf
            .iter()
            .zip(class_name.bytes())
            .all(|(&u, b)| u == u16::from(b))
}

unsafe extern "system" fn apply_font_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if lparam.0 == 0 {
        return BOOL(1);
    }
    let _ = std::panic::catch_unwind(|| unsafe {
        let swap = &*(lparam.0 as *const FontSwap);
        let mut buf = [0u16; 48];
        let len = GetClassNameW(hwnd, &mut buf).max(0) as usize;
        if matches_ascii_class(&buf[..len], segmented::CLASS_NAME_STR) {
            segmented::update_style(hwnd, (swap.new[0], swap.new[1]), swap.dpi);
            return;
        }
        if matches_ascii_class(&buf[..len], dropdown::CLASS_NAME_STR) {
            dropdown::update_style(hwnd, swap.new[0], swap.dpi);
            return;
        }
        let cur = SendMessageW(hwnd, WM_GETFONT, None, None).0 as isize;
        if cur != 0
            && let Some(idx) = swap
                .old
                .iter()
                .position(|f| !f.is_invalid() && f.0 as isize == cur)
        {
            let next = swap.new[idx];
            if !next.is_invalid() {
                SendMessageW(
                    hwnd,
                    WM_SETFONT,
                    Some(WPARAM(next.0 as usize)),
                    Some(LPARAM(0)),
                );
            }
        }
    });
    BOOL(1)
}
