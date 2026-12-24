//! macOS 15 风格自定义分段控件（`VooCatSegmented`）：凹槽轨道 + 悬浮白色选中胶囊。
//! 兼容 `CB_GETCURSEL` 查询与 `CBN_SELCHANGE` 通知，支持鼠标悬停点击与左右/Home/End 方向键切换。
//! 子模块导航：分段绘制与命中 `paint`、窗口过程与交互处理 `proc`。

use whisker_render::frame::Frame;
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::Graphics::Gdi::{HBRUSH, HFONT, InvalidateRect};
use windows::Win32::UI::WindowsAndMessaging::{
    CB_GETCURSEL, CreateWindowExW, GWLP_USERDATA, GetWindowLongPtrW, HMENU, SendMessageW,
    SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASS_STYLES, WS_CHILD, WS_TABSTOP,
    WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use super::{SurfaceRole, WM_MOUSELEAVE_MSG, dpi_scale, scale_dpi};

mod paint;
mod proc;
use proc::seg_proc;

pub(crate) const CLASS_NAME_STR: &str = "VooCatSegmented";
const CLASS_NAME: PCWSTR = w!("VooCatSegmented");

/// 创建分段控件所需的逻辑尺寸与选项描述。
pub(crate) struct SegmentedSpec<'a> {
    pub(crate) labels: &'a [&'a str],
    pub(crate) selected: usize,
    pub(crate) bg: SurfaceRole,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) id: i32,
}

struct SegState {
    labels: Vec<String>,
    selected: usize,
    hovered: Option<usize>,
    pressed: Option<usize>,
    focused: bool,
    bg: SurfaceRole,
    acrylic: bool,
    backdrop_slice: Option<Frame>,
    font_normal: HFONT,
    font_selected: HFONT,
    dpi: i32,
}

/// 创建并挂载一个 macOS 15 风格分段控件（`fonts` 为 `(常规, 半粗)` 句柄，需由调用方保持存活）。
pub(crate) unsafe fn create_segmented(
    parent: HWND,
    inst: HINSTANCE,
    fonts: (HFONT, HFONT),
    dpi: i32,
    spec: &SegmentedSpec<'_>,
) -> HWND {
    let _ = unsafe {
        crate::register_window_class(
            CLASS_NAME,
            inst,
            WNDCLASS_STYLES(0),
            Some(seg_proc),
            HBRUSH::default(),
        )
    };
    let count = spec.labels.len().max(1);
    let state = Box::new(SegState {
        labels: spec.labels.iter().map(|s| (*s).to_string()).collect(),
        selected: spec.selected.min(count - 1),
        hovered: None,
        pressed: None,
        focused: false,
        bg: spec.bg,
        acrylic: false,
        backdrop_slice: None,
        font_normal: fonts.0,
        font_selected: fonts.1,
        dpi: dpi.max(96),
    });
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS_NAME,
            PCWSTR::null(),
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0),
            scale_dpi(spec.x, dpi),
            scale_dpi(spec.y, dpi),
            scale_dpi(spec.w, dpi),
            scale_dpi(spec.h, dpi),
            Some(parent),
            Some(HMENU(spec.id as isize as *mut core::ffi::c_void)),
            Some(inst),
            None,
        )
    }
    .unwrap_or_default();
    if hwnd.is_invalid() {
        return hwnd;
    }
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
    }
    hwnd
}

/// 切换分段控件的 Win11 DWM Acrylic 合成模式（变化时触发重绘）。
pub(crate) unsafe fn set_acrylic(hwnd: HWND, acrylic: bool) {
    if hwnd.is_invalid() {
        return;
    }
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return;
    }
    unsafe {
        let st = &mut *(raw as *mut SegState);
        if st.acrylic != acrylic {
            st.acrylic = acrylic;
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

/// 为分段控件更新父窗磨砂背板切片（尺寸与像素内容未变化时不触发重绘，避免重绘循环）。
pub(crate) unsafe fn set_backdrop(hwnd: HWND, slice: Option<Frame>) {
    if hwnd.is_invalid() {
        return;
    }
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw == 0 {
        return;
    }
    unsafe {
        let st = &mut *(raw as *mut SegState);
        let same = match (&st.backdrop_slice, &slice) {
            (None, None) => true,
            (Some(a), Some(b)) => a.width == b.width && a.height == b.height && a.rgba == b.rgba,
            _ => false,
        };
        if !same {
            st.backdrop_slice = slice;
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

/// 读取当前选中段索引。
pub(crate) unsafe fn get_sel(hwnd: HWND) -> usize {
    if hwnd.is_invalid() {
        return 0;
    }
    unsafe { SendMessageW(hwnd, CB_GETCURSEL, None, None).0.max(0) as usize }
}

/// 在 `WM_DPICHANGED` 后同步刷新字体与 DPI。
pub(crate) unsafe fn update_style(hwnd: HWND, fonts: (HFONT, HFONT), dpi: i32) {
    if hwnd.is_invalid() {
        return;
    }
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if raw != 0 {
        unsafe {
            let st = &mut *(raw as *mut SegState);
            st.font_normal = fonts.0;
            st.font_selected = fonts.1;
            st.dpi = dpi.max(96);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}
