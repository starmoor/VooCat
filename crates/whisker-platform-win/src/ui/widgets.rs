//! 自绘 `BS_OWNERDRAW` 控件子类化：将 Win32 按钮、开关、卡通贴纸按钮与纯文字链接渲染为对应风格并叠加 ClearType 文字。
//! 保持与原生 `BM_GETCHECK` / `BM_SETCHECK` / `BN_CLICKED` 与 `IsDialogMessageW` 键盘导航完全兼容。
//! 子模块导航：卡通贴纸按钮渲染 `cartoon`、背板合成与绘制 `draw`。

mod cartoon;
mod draw;

use whisker_render::ui::controls::{ButtonKind, ToggleAlign};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GWLP_USERDATA, GWLP_WNDPROC, GetClientRect, GetWindowLongPtrW,
    IDC_HAND, LoadCursorW, SetCursor, SetWindowLongPtrW, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_ENABLE, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_SETCURSOR, WM_SETFOCUS, WM_SETFONT, WM_SETTEXT,
    WNDPROC,
};

pub(crate) use draw::{
    composite_premul_over, draw_owner_item_acrylic, draw_owner_item_with_backdrop, slice_backdrop,
};

use super::{SurfaceRole, WM_MOUSELEAVE_MSG};

const BM_GETCHECK_MSG: u32 = 0x00F0;
const BM_SETCHECK_MSG: u32 = 0x00F1;

/// 控件外观种类（语义底色在绘制时按当前主题解析，用于抗锯齿边缘融合）。
#[derive(Debug, Clone, Copy)]
pub(crate) enum WidgetKind {
    Push {
        kind: ButtonKind,
        bg: SurfaceRole,
    },
    /// 毛玻璃浮窗透明外角按钮：将透明底按钮帧合成到父窗磨砂切片，消除四角直角底框。
    FrostedPush {
        kind: ButtonKind,
    },
    Toggle {
        align: ToggleAlign,
        bg: SurfaceRole,
    },
    Checkbox {
        bg: SurfaceRole,
    },
    Cartoon {
        primary: bool,
        color_key: [u8; 4],
    },
    /// 纯文字蓝色链接；`bg = None` 时贴入父窗磨砂切片透出 80% 模糊底。
    Link {
        bg: Option<SurfaceRole>,
    },
}

pub(super) struct CtrlVisual {
    pub(super) kind: WidgetKind,
    prev_proc: WNDPROC,
    pub(super) hovered: bool,
    pub(super) pressed: bool,
    pub(super) checked: bool,
}

/// 查询已挂载 `BS_OWNERDRAW` 控件绑定的父表面语义底色（用于 `WM_CTLCOLORBTN` 对齐卡片或底板）。
pub(crate) unsafe fn surface_role(hwnd: HWND) -> Option<SurfaceRole> {
    if hwnd.is_invalid() {
        return None;
    }
    let target = widget_proc as *const () as isize;
    // SAFETY: 先校验窗口过程确为 `widget_proc`，确保 `GWLP_USERDATA` 指向本模块分配的 `CtrlVisual`。
    unsafe {
        if GetWindowLongPtrW(hwnd, GWLP_WNDPROC) != target {
            return None;
        }
        let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        (raw != 0).then(|| match (*(raw as *const CtrlVisual)).kind {
            WidgetKind::Push { bg, .. }
            | WidgetKind::Toggle { bg, .. }
            | WidgetKind::Checkbox { bg } => Some(bg),
            WidgetKind::Link { bg } => bg,
            WidgetKind::FrostedPush { .. } | WidgetKind::Cartoon { .. } => None,
        })?
    }
}

/// 为已创建的 `BS_OWNERDRAW` 按钮挂载自绘状态与悬停/点击子类过程（重复调用时原地更新，防泄漏与递归子类化）。
pub(crate) unsafe fn attach_widget(hwnd: HWND, kind: WidgetKind, checked: bool) {
    if hwnd.is_invalid() {
        return;
    }
    let target = widget_proc as *const () as isize;
    // SAFETY: 仅在同一 UI 线程操作已校验非空的 `hwnd`。
    unsafe {
        if GetWindowLongPtrW(hwnd, GWLP_WNDPROC) == target {
            let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            if raw != 0 {
                let vis = &mut *(raw as *mut CtrlVisual);
                (vis.kind, vis.checked) = (kind, checked);
                let _ = InvalidateRect(Some(hwnd), None, false);
                return;
            }
        }
        let ptr = Box::into_raw(Box::new(CtrlVisual {
            kind,
            prev_proc: None,
            hovered: false,
            pressed: false,
            checked,
        }));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, target);
        (*ptr).prev_proc = std::mem::transmute::<isize, WNDPROC>(prev);
    }
}

/// 在父窗口 `WM_DRAWITEM` 中绘制单个已挂载的 `BS_OWNERDRAW` 控件。
pub(crate) unsafe fn draw_owner_item(dis: &DRAWITEMSTRUCT, dpi: i32) -> bool {
    unsafe { draw_owner_item_with_backdrop(dis, dpi, HWND::default(), None) }
}

fn is_toggleable(kind: WidgetKind) -> bool {
    matches!(
        kind,
        WidgetKind::Toggle { .. } | WidgetKind::Checkbox { .. }
    )
}

fn point_inside_client(hwnd: HWND, lparam: LPARAM) -> bool {
    let (x, y) = (
        (lparam.0 & 0xFFFF) as i16 as i32,
        ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    );
    let mut rc = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rc).is_ok()
            && x >= rc.left
            && x < rc.right
            && y >= rc.top
            && y < rc.bottom
    }
}

unsafe fn call_prev(prev: WNDPROC, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if prev.is_some() {
            CallWindowProcW(prev, hwnd, msg, wp, lp)
        } else {
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

unsafe extern "system" fn widget_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: 同一 UI 线程且参数由 Win32 消息派发传入。
        unsafe { widget_proc_inner(hwnd, msg, wparam, lparam) }
    }))
    .unwrap_or(LRESULT(0))
}

unsafe fn widget_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if msg == WM_NCDESTROY {
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
        let boxed = unsafe { Box::from_raw(raw as *mut CtrlVisual) };
        return unsafe { call_prev(boxed.prev_proc, hwnd, msg, wparam, lparam) };
    }
    // SAFETY: 同一 UI 线程且在调用 `prev_proc` 前仅拷贝必要值或结束可变借用。
    let (prev, kind) = unsafe {
        let vis = &*(raw as *const CtrlVisual);
        (vis.prev_proc, vis.kind)
    };
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR if matches!(kind, WidgetKind::Link { .. }) => {
            if let Ok(cur) = unsafe { LoadCursorW(None, IDC_HAND) } {
                unsafe { SetCursor(Some(cur)) };
                return LRESULT(1);
            }
            unsafe { call_prev(prev, hwnd, msg, wparam, lparam) }
        }
        BM_GETCHECK_MSG => {
            LRESULT(usize::from(unsafe { (*(raw as *const CtrlVisual)).checked }) as isize)
        }
        BM_SETCHECK_MSG => unsafe {
            (*(raw as *mut CtrlVisual)).checked = wparam.0 != 0;
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        },
        WM_MOUSEMOVE => {
            if unsafe { !std::mem::replace(&mut (*(raw as *mut CtrlVisual)).hovered, true) } {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            unsafe { call_prev(prev, hwnd, msg, wparam, lparam) }
        }
        WM_MOUSELEAVE_MSG => unsafe {
            let vis = &mut *(raw as *mut CtrlVisual);
            (vis.hovered, vis.pressed) = (false, false);
            let _ = InvalidateRect(Some(hwnd), None, false);
            call_prev(prev, hwnd, msg, wparam, lparam)
        },
        WM_LBUTTONDBLCLK => unsafe { widget_proc(hwnd, WM_LBUTTONDOWN, wparam, lparam) },
        WM_LBUTTONDOWN | WM_KEYDOWN if msg == WM_LBUTTONDOWN || wparam.0 == VK_SPACE.0 as usize => unsafe {
            (*(raw as *mut CtrlVisual)).pressed = true;
            let _ = InvalidateRect(Some(hwnd), None, false);
            call_prev(prev, hwnd, msg, wparam, lparam)
        },
        WM_LBUTTONUP | WM_KEYUP if msg == WM_LBUTTONUP || wparam.0 == VK_SPACE.0 as usize => {
            let trigger = msg == WM_KEYUP
                || (unsafe { GetCapture() == hwnd } && point_inside_client(hwnd, lparam));
            unsafe {
                let vis = &mut *(raw as *mut CtrlVisual);
                if std::mem::replace(&mut vis.pressed, false) && trigger && is_toggleable(vis.kind)
                {
                    vis.checked = !vis.checked;
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                call_prev(prev, hwnd, msg, wparam, lparam)
            }
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => unsafe {
            (*(raw as *mut CtrlVisual)).pressed = false;
            let _ = InvalidateRect(Some(hwnd), None, false);
            call_prev(prev, hwnd, msg, wparam, lparam)
        },
        WM_ENABLE | WM_SETFOCUS | WM_KILLFOCUS | WM_SETTEXT | WM_SETFONT => unsafe {
            if msg == WM_KILLFOCUS {
                (*(raw as *mut CtrlVisual)).pressed = false;
            }
            let r = call_prev(prev, hwnd, msg, wparam, lparam);
            let _ = InvalidateRect(Some(hwnd), None, false);
            r
        },
        _ => unsafe { call_prev(prev, hwnd, msg, wparam, lparam) },
    }
}
