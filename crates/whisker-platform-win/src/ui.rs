//! Windows 共享 macOS 15 风格 UI 基础设施：Per-Monitor DPI 缩放、目标显示器工作区、主题/字体缓存与 DWM 窗口外观。
//! 子模块导航：字体方案 `fonts`、SFNT 解析 `sfnt`、系统深浅主题 `theme`、自绘弹出菜单 `menu`、自绘按钮与开关 `widgets`、分段控件 `segmented`。

use std::{cell::RefCell, io, mem::size_of, sync::Once};

use whisker_render::{
    frame::Frame,
    text::Font,
    ui::{PanelSurface, colorref, controls::render_panel_bg_with_backdrop},
};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    CreateSolidBrush, DEFAULT_PITCH, DIB_RGB_COLORS, DeleteObject, EndPaint, FF_DONTCARE,
    GetMonitorInfoW, HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromPoint, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SetBkColor, SetBkMode,
    SetDIBitsToDevice, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::{
    ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
};
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetCursorPos, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW, SetWindowPos, SystemParametersInfoW,
    ULW_ALPHA, UpdateLayeredWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_SETFONT,
};

use crate::{to_io, to_wide, top_down_bgra_info};

pub(crate) mod fonts;
pub(crate) mod menu;
pub(crate) mod segmented;
mod sfnt;
pub(crate) mod theme;
pub(crate) mod widgets;

pub(crate) use menu::{menu_style, reset_menu_style, set_menu_style};
pub(crate) use theme::{SurfaceRole, apply_fonts_to_tree, apply_window_chrome};

/// `DM_GETDEFID` 对话框默认按钮查询消息。
pub(crate) const DM_GETDEFID: u32 = 0x0400;
/// `WM_MOUSELEAVE` 悬停离开消息（配合 `TrackMouseEvent`）。
pub(crate) const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const DC_HASDEFID: usize = 0x534B;
/// ComCtl32 v6 单行输入框占位提示消息。
const EM_SETCUEBANNER: u32 = 0x1501;

static COMMON_CONTROLS: Once = Once::new();

thread_local! {
    /// 复用的 32 位 BGRA 临时缓冲，避免每次重绘面板或自绘控件重复堆分配。
    static BGRA_SCRATCH: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// 构造 `DM_GETDEFID` 返回值，使 `IsDialogMessageW` 在回车时触发指定默认按钮。
pub(crate) fn def_id_result(id: i32) -> LRESULT {
    LRESULT(((DC_HASDEFID << 16) | (id as usize & 0xFFFF)) as isize)
}

/// 按当前 DPI 创建的一组 ClearType UI 字体，随结构体释放自动销毁。
pub(crate) struct UiFonts {
    pub(crate) body: HFONT,
    pub(crate) semibold: HFONT,
    pub(crate) section: HFONT,
    pub(crate) caption: HFONT,
}

impl UiFonts {
    pub(crate) fn new(dpi: i32) -> Self {
        let face = fonts::active_face();
        let base_w = u32::from(fonts::active_weight());
        let strong_w = match base_w {
            ..=350 => 500,
            351..=450 => 600,
            451..=550 => 700,
            _ => 800,
        };
        let make = |pt: i32, weight: u32| -> HFONT {
            // SAFETY: `face` 为当前激活的 UTF-8 字体族名，句柄归本结构体独占管理。
            unsafe {
                crate::create_font(
                    &face,
                    -scale_dpi(pt, dpi),
                    weight as i32,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
                )
            }
        };
        Self {
            body: make(13, base_w),
            semibold: make(13, strong_w),
            section: make(12, strong_w),
            caption: make(12, base_w),
        }
    }

    /// 复制四个槽位句柄以便在释放 `RefCell` 后完成子控件树字体替换。
    pub(crate) const fn handles(&self) -> [HFONT; 4] {
        [self.body, self.semibold, self.section, self.caption]
    }
}

impl Drop for UiFonts {
    fn drop(&mut self) {
        for f in [self.body, self.semibold, self.section, self.caption] {
            if !f.is_invalid() {
                // SAFETY: 句柄由 `UiFonts::new` 创建且已不再被外部持有。
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(f.0));
                }
            }
        }
    }
}

/// macOS 15 面板常用的 GDI 实色画刷集合（随当前浅/深主题生成），析构时自动销毁。
pub(crate) struct UiBrushes {
    pub(crate) window_bg: HBRUSH,
    pub(crate) card_bg: HBRUSH,
    pub(crate) input_bg: HBRUSH,
    pub(crate) input_disabled_bg: HBRUSH,
}

impl UiBrushes {
    pub(crate) fn new() -> Self {
        let t = theme::current();
        let solid = |rgba: [u8; 4]| -> HBRUSH {
            // SAFETY: `CreateSolidBrush` 返回独占 GDI 画刷，由 `Drop` 释放。
            unsafe { CreateSolidBrush(COLORREF(colorref(rgba))) }
        };
        Self {
            window_bg: solid(t.window_bg),
            card_bg: solid(t.card_bg),
            input_bg: solid(t.input_bg),
            input_disabled_bg: solid(t.input_disabled_bg),
        }
    }
}

impl Drop for UiBrushes {
    fn drop(&mut self) {
        for b in [
            self.window_bg,
            self.card_bg,
            self.input_bg,
            self.input_disabled_bg,
        ] {
            if !b.is_invalid() {
                // SAFETY: 句柄由 `UiBrushes::new` 创建并独占。
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(b.0));
                }
            }
        }
    }
}

/// 逻辑像素坐标下的子控件描述，避免创建函数参数过多。
pub(crate) struct ChildSpec<'a> {
    pub(crate) class: &'a str,
    pub(crate) text: &'a str,
    pub(crate) style: WINDOW_STYLE,
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) id: i32,
}

/// 确保已初始化 ComCtl32 标准控件与默认 UI 字体（仅执行一次）。
pub(crate) fn init_common_controls() {
    COMMON_CONTROLS.call_once(|| {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        };
        // SAFETY: 结构体大小与标志均为只读常量，可在 UI 线程重复安全调用。
        unsafe {
            let _ = InitCommonControlsEx(&icc);
        }
        fonts::init_default();
    });
}

/// 向全部已打开的 Windows UI 窗口与弹出菜单广播主题或字体热更新。
pub(crate) fn broadcast_appearance_change(font_changed: bool) {
    crate::debug_window::refresh_appearance(font_changed);
    crate::settings_dialog::refresh_appearance(font_changed);
    crate::onboard_input::refresh_appearance(font_changed);
    crate::chat_input::refresh_appearance(font_changed);
    menu::refresh_appearance();
}

/// 进程退出前释放私有字体注册与缓存的菜单字体（须在所有 UI 窗口销毁后调用）。
pub(crate) fn cleanup() {
    fonts::cleanup();
}

/// 按当前 DPI 创建子控件并设置字体。
pub(crate) unsafe fn spawn_child(
    parent: HWND,
    inst: windows::Win32::Foundation::HINSTANCE,
    font: HFONT,
    dpi: i32,
    spec: &ChildSpec<'_>,
) -> HWND {
    unsafe {
        crate::create_child_control(
            parent,
            inst,
            font,
            spec.class,
            spec.text,
            spec.style,
            scale_dpi(spec.x, dpi),
            scale_dpi(spec.y, dpi),
            scale_dpi(spec.w, dpi),
            scale_dpi(spec.h, dpi),
            spec.id as isize,
        )
    }
}

/// 按逻辑坐标重定位并缩放子控件（用于 `WM_DPICHANGED` 与动态切换）。
pub(crate) unsafe fn move_child(hwnd: HWND, dpi: i32, x: i32, y: i32, w: i32, h: i32) {
    if hwnd.is_invalid() {
        return;
    }
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            scale_dpi(x, dpi),
            scale_dpi(y, dpi),
            scale_dpi(w, dpi),
            scale_dpi(h, dpi),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// 为子控件更新字体（不立即触发整窗擦除）。
pub(crate) unsafe fn set_child_font(hwnd: HWND, font: HFONT) {
    if hwnd.is_invalid() || font.is_invalid() {
        return;
    }
    unsafe {
        SendMessageW(
            hwnd,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(0)),
        );
    }
}

/// 为单行 `EDIT` 控件设置浅色占位提示（聚焦时保持可见，需 ComCtl32 v6 清单）。
pub(crate) unsafe fn set_cue_banner(edit: HWND, text: &str) {
    if edit.is_invalid() {
        return;
    }
    let wide = to_wide(text);
    unsafe {
        SendMessageW(
            edit,
            EM_SETCUEBANNER,
            Some(WPARAM(1)),
            Some(LPARAM(wide.as_ptr() as isize)),
        );
    }
}

/// 统一处理 `WM_CTLCOLORSTATIC` 的文字与背景色。
pub(crate) unsafe fn ctlcolor_static(
    hdc: HDC,
    text_rgba: [u8; 4],
    bg_rgba: [u8; 4],
    brush: HBRUSH,
) -> LRESULT {
    unsafe {
        SetTextColor(hdc, COLORREF(colorref(text_rgba)));
        SetBkColor(hdc, COLORREF(colorref(bg_rgba)));
        SetBkMode(hdc, TRANSPARENT);
    }
    LRESULT(brush.0 as isize)
}

/// 统一处理 `WM_CTLCOLOREDIT`（按启用状态与当前主题切换底色与字色）。
pub(crate) unsafe fn ctlcolor_edit(hdc: HDC, ctrl: HWND, brushes: &UiBrushes) -> LRESULT {
    let t = theme::current();
    let enabled = !ctrl.is_invalid() && unsafe { IsWindowEnabled(ctrl).as_bool() };
    let (fg, bg, brush) = if enabled {
        (t.text_primary, t.input_bg, brushes.input_bg)
    } else {
        (
            t.text_disabled,
            t.input_disabled_bg,
            brushes.input_disabled_bg,
        )
    };
    unsafe {
        SetTextColor(hdc, COLORREF(colorref(fg)));
        SetBkColor(hdc, COLORREF(colorref(bg)));
    }
    LRESULT(brush.0 as isize)
}

/// 统一处理 `WM_CTLCOLORLISTBOX`。
pub(crate) unsafe fn ctlcolor_listbox(hdc: HDC, brushes: &UiBrushes) -> LRESULT {
    let t = theme::current();
    unsafe {
        SetTextColor(hdc, COLORREF(colorref(t.text_primary)));
        SetBkColor(hdc, COLORREF(colorref(t.input_bg)));
    }
    LRESULT(brushes.input_bg.0 as isize)
}

/// 局部失效一段逻辑矩形区域（用于焦点环增量重绘）。
pub(crate) unsafe fn invalidate_logical(hwnd: HWND, dpi: i32, x: i32, y: i32, w: i32, h: i32) {
    if hwnd.is_invalid() {
        return;
    }
    let rc = RECT {
        left: scale_dpi(x, dpi),
        top: scale_dpi(y, dpi),
        right: scale_dpi(x + w, dpi),
        bottom: scale_dpi(y + h, dpi),
    };
    unsafe {
        let _ = InvalidateRect(Some(hwnd), Some(&rc), false);
    }
}

/// 将逻辑客户区尺寸按指定 DPI 与窗口样式换算为包含标题栏与边框的物理外框尺寸。
pub(crate) fn outer_size_for_client(
    logical_w: i32,
    logical_h: i32,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    dpi: i32,
) -> (i32, i32) {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: scale_dpi(logical_w, dpi),
        bottom: scale_dpi(logical_h, dpi),
    };
    // SAFETY: `rc` 为本栈帧可写矩形。
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, ex_style, dpi.max(96) as u32);
    }
    (
        rc.right.saturating_sub(rc.left).max(1),
        rc.bottom.saturating_sub(rc.top).max(1),
    )
}

/// 将物理窗口左上角钳制到目标显示器工作区内。
pub(crate) fn clamp_to_work(x: i32, y: i32, w: i32, h: i32, work: RECT) -> (i32, i32) {
    let max_x = work.right.saturating_sub(w).max(work.left);
    let max_y = work.bottom.saturating_sub(h).max(work.top);
    (x.clamp(work.left, max_x), y.clamp(work.top, max_y))
}

/// 计算物理窗口在目标显示器工作区内的居中位置。
pub(crate) fn center_in_work(w: i32, h: i32, work: RECT) -> (i32, i32) {
    let cx = work
        .left
        .saturating_add(work.right.saturating_sub(work.left).saturating_sub(w) / 2);
    let cy = work
        .top
        .saturating_add(work.bottom.saturating_sub(work.top).saturating_sub(h) / 2);
    clamp_to_work(cx, cy, w, h, work)
}

/// 读取当前光标所在显示器的 DPI 与工作区。
pub(crate) fn cursor_dpi_and_work() -> (i32, RECT) {
    let mut pt = POINT::default();
    // SAFETY: 只读光标坐标，失败回退 (0, 0)。
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    (dpi_for_point(pt.x, pt.y), work_area_for_point(pt.x, pt.y))
}

/// 将不透明 RGBA `Frame` 直接经 `SetDIBitsToDevice` 贴到 GDI 设备上下文。
pub(crate) unsafe fn blit_frame(hdc: HDC, x: i32, y: i32, frame: &Frame) {
    let (Ok(w), Ok(h)) = (i32::try_from(frame.width), i32::try_from(frame.height)) else {
        return;
    };
    if w <= 0 || h <= 0 {
        return;
    }
    let len = match (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
    {
        Some(n) if n == frame.rgba.len() => n,
        _ => return,
    };
    let bmi = top_down_bgra_info(w, h);
    let _ = BGRA_SCRATCH.try_with(|cell| {
        if let Ok(mut buf) = cell.try_borrow_mut() {
            if buf.len() < len {
                buf.resize(len, 0);
            }
            frame.copy_as_bgra(&mut buf[..len]);
            // SAFETY: `buf[..len]` 与 `bmi` 尺寸严格匹配，`hdc` 在当前绘制期间有效。
            unsafe {
                let _ = SetDIBitsToDevice(
                    hdc,
                    x,
                    y,
                    frame.width,
                    frame.height,
                    0,
                    0,
                    0,
                    frame.height,
                    buf.as_ptr().cast(),
                    &bmi,
                    DIB_RGB_COLORS,
                );
            }
        }
    });
}

/// 在 `WM_PAINT` 中绘制整张面板背景（底色 + 分组卡片 + 分隔线 + 输入框描边）。
pub(crate) unsafe fn paint_panel_bg(hwnd: HWND, dpi: i32, surface: &PanelSurface<'_>) {
    unsafe { paint_panel_bg_with_backdrop(hwnd, dpi, surface, None) };
}

/// 在 `WM_PAINT` 中绘制带可选高斯模糊背板的面板背景。
pub(crate) unsafe fn paint_panel_bg_with_backdrop(
    hwnd: HWND,
    dpi: i32,
    surface: &PanelSurface<'_>,
    backdrop: Option<&Frame>,
) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc = RECT::default();
    if !hdc.is_invalid() && unsafe { GetClientRect(hwnd, &mut rc).is_ok() } {
        let (pw, ph) = (
            rc.right.saturating_sub(rc.left).max(0) as u32,
            rc.bottom.saturating_sub(rc.top).max(0) as u32,
        );
        if let Some(f) = render_panel_bg_with_backdrop(
            pw,
            ph,
            dpi_scale(dpi),
            theme::current(),
            surface,
            backdrop,
        ) {
            unsafe { blit_frame(hdc, 0, 0, &f) };
        }
    }
    unsafe {
        let _ = EndPaint(hwnd, &ps);
    }
}

/// 将逻辑像素按指定 DPI（96 为 1.0）四舍五入换算为物理像素。
pub(crate) fn scale_dpi(logical: i32, dpi: i32) -> i32 {
    let d = dpi.max(96);
    if logical >= 0 {
        ((i64::from(logical) * i64::from(d) + 48) / 96) as i32
    } else {
        -(((i64::from(-logical) * i64::from(d) + 48) / 96) as i32)
    }
}

/// 将整数 DPI 转为浮点缩放因子（至少 1.0）。
pub(crate) fn dpi_scale(dpi: i32) -> f32 {
    dpi.max(96) as f32 / 96.0
}

/// 查询指定窗口所在显示器的有效 DPI（至少 96）。
pub(crate) fn dpi_for_window(hwnd: HWND) -> i32 {
    if hwnd.is_invalid() {
        96
    } else {
        (unsafe { GetDpiForWindow(hwnd) } as i32).max(96)
    }
}

/// 查询给定物理屏幕坐标所在显示器的有效 DPI（至少 96）。
pub(crate) fn dpi_for_point(x: i32, y: i32) -> i32 {
    let pt = POINT { x, y };
    unsafe {
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        if !mon.is_invalid() && GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() {
            (dx as i32).max(96)
        } else {
            96
        }
    }
}

/// 查询给定物理屏幕坐标所在显示器的工作区（避开任务栏）；失败回退主屏工作区。
pub(crate) fn work_area_for_point(x: i32, y: i32) -> RECT {
    let pt = POINT { x, y };
    // SAFETY: 结构体已初始化 cbSize，仅执行只读查询。
    unsafe {
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !mon.is_invalid() {
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                return mi.rcWork;
            }
        }
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        work
    }
}

/// 使用当前激活的 UI 字体执行回调；若缺少可用字体则返回 `None`。
pub(crate) fn with_ui_font<R>(f: impl FnOnce(&Font) -> R) -> Option<R> {
    fonts::with_menu_font(f)
}

/// 将预乘 RGBA `Frame` 拷贝进预分配的 32 位自上而下 BGRA DIB 并经 `UpdateLayeredWindow` 提交上屏。
///
/// # Safety
/// `mem_dc` 必须已选中与 `bits` 匹配的 DIB，且 `bits` 至少包含 `frame.width * frame.height * 4` 字节。
pub(crate) unsafe fn present_layered(
    hwnd: HWND,
    mem_dc: HDC,
    bits: *mut core::ffi::c_void,
    frame: &Frame,
    pos: Option<(i32, i32)>,
) -> io::Result<()> {
    let (Ok(w), Ok(h)) = (i32::try_from(frame.width), i32::try_from(frame.height)) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "帧尺寸超出 Win32 范围",
        ));
    };
    let len = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "帧字节数溢出"))?;
    if frame.rgba.len() != len || bits.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "帧缓冲与 DIB 尺寸不匹配",
        ));
    }
    // SAFETY: 由调用方保证 bits 指向足够大的可写 DIB 像素区。
    let dst = unsafe { std::slice::from_raw_parts_mut(bits as *mut u8, len) };
    frame.copy_as_bgra(dst);
    let size = SIZE { cx: w, cy: h };
    let src = POINT { x: 0, y: 0 };
    let dst_pt = pos.map(|(x, y)| POINT { x, y });
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    // SAFETY: hwnd 与 mem_dc 在调用期间有效。
    unsafe {
        UpdateLayeredWindow(
            hwnd,
            None,
            dst_pt.as_ref().map(|p| p as *const POINT),
            Some(&size),
            Some(mem_dc),
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .map_err(to_io)
    }
}
