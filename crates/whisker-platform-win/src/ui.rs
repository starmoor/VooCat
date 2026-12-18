//! Windows 共享 macOS 15 风格 UI 基础设施：Per-Monitor DPI 缩放、目标显示器工作区、主题/字体缓存与 DWM 窗口外观。
//! 子模块导航：原生文件选择框 `file_dialog`、字体方案 `fonts`、SFNT 解析 `sfnt`、系统深浅主题 `theme`、DPI 几何与表面绘制 `surface`、自绘弹出菜单 `menu`、可滚动模型选择器 `model_picker`、自绘按钮与开关 `widgets`、分段控件 `segmented`。

use std::{mem::size_of, sync::Once};

use whisker_render::{text::Font, ui::colorref};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateSolidBrush, DEFAULT_PITCH, DeleteObject,
    FF_DONTCARE, HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect, OUT_DEFAULT_PRECIS, SetBkColor,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::{
    ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetWindowPos, WINDOW_STYLE, WM_SETFONT,
};

use crate::to_wide;

pub(crate) mod file_dialog;
pub(crate) mod fonts;
pub(crate) mod menu;
pub(crate) mod model_picker;
pub(crate) mod segmented;
mod sfnt;
mod surface;
pub(crate) mod theme;
pub(crate) mod widgets;

pub(crate) use surface::{
    blit_frame, center_in_work, clamp_to_work, cursor_dpi_and_work, dpi_for_point, dpi_for_window,
    dpi_scale, outer_size_for_client, paint_panel_bg, present_layered, scale_dpi,
    work_area_for_point,
};
pub(crate) use theme::{SurfaceRole, apply_fonts_to_tree, apply_window_chrome, ctlcolor_btn};

/// `DM_GETDEFID` 对话框默认按钮查询消息。
pub(crate) const DM_GETDEFID: u32 = 0x0400;
/// `WM_MOUSELEAVE` 悬停离开消息（配合 `TrackMouseEvent`）。
pub(crate) const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const DC_HASDEFID: usize = 0x534B;
/// ComCtl32 v6 单行输入框占位提示消息。
const EM_SETCUEBANNER: u32 = 0x1501;

static COMMON_CONTROLS: Once = Once::new();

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

/// 使用当前激活的 UI 字体执行回调；若缺少可用字体则返回 `None`。
pub(crate) fn with_ui_font<R>(f: impl FnOnce(&Font) -> R) -> Option<R> {
    fonts::with_menu_font(f)
}
