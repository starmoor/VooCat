//! Windows UI 共享 GDI 资源缓存：按 DPI 管理的 ClearType 字体集合、实色画刷集合与子控件描述。

use whisker_render::ui::colorref;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateSolidBrush, DEFAULT_PITCH, DeleteObject,
    FF_DONTCARE, HBRUSH, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS,
};
use windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE;

use super::{fonts, scale_dpi, theme};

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
        let body_pt = fonts::effective_body_pt();
        let small_pt = fonts::effective_small_pt();
        let strong_w = match base_w {
            ..=350 => 500,
            351..=550 => 600,
            _ => 700,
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
            body: make(body_pt, base_w),
            semibold: make(body_pt, strong_w),
            section: make(small_pt, strong_w),
            caption: make(small_pt, base_w),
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
