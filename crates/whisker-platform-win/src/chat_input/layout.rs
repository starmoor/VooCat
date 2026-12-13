//! 快捷聊天栏的几何布局常量、输入框底色画刷、真圆角区域裁剪与猫头锚点落位计算。

use whisker_core::geom::Point;
use whisker_render::ui::{
    InputSpec, colorref,
    controls::{CALL_INPUT_DARK, CALL_INPUT_LIGHT},
};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, CreateSolidBrush, DeleteObject, HBRUSH, HGDIOBJ, SetWindowRgn,
};

use super::CHAT_CORNER_RADIUS;
use crate::ui::{clamp_to_work, scale_dpi, theme, work_area_for_point};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::chat_input) struct Rect2(
    pub(in crate::chat_input) i32,
    pub(in crate::chat_input) i32,
    pub(in crate::chat_input) i32,
    pub(in crate::chat_input) i32,
);

impl Rect2 {
    /// 原生 `EDIT` 严格内缩于 10px 圆角输入框直边内区（左右各留 14px、上下各留 7px），杜绝矩形边角外露。
    pub(in crate::chat_input) const fn edit_inner(self) -> Self {
        Self(self.0 + 14, self.1 + 7, self.2 - 28, self.3 - 14)
    }

    pub(in crate::chat_input) const fn to_input(self, focused: bool) -> InputSpec {
        InputSpec::new(
            self.0 as f32,
            self.1 as f32,
            self.2 as f32,
            self.3 as f32,
            focused,
            true,
        )
    }
}

pub(in crate::chat_input) const CHAT_INPUT: Rect2 = Rect2(14, 14, 256, 34);
pub(in crate::chat_input) const SEND_BTN: Rect2 = Rect2(278, 16, 64, 30);
pub(in crate::chat_input) const HINT_RECT: Rect2 = Rect2(16, 54, 324, 18);

/// 与 `render_frosted_call_bg` 圆角输入框内部填充 100% 字节级一致的实色 GDI 画刷。
pub(crate) struct ChatInputBrush(pub(in crate::chat_input) HBRUSH);

impl ChatInputBrush {
    pub(in crate::chat_input) fn current_rgba() -> [u8; 4] {
        if theme::is_dark() {
            CALL_INPUT_DARK
        } else {
            CALL_INPUT_LIGHT
        }
    }

    pub(in crate::chat_input) fn new() -> Self {
        // SAFETY: 创建独占实色画刷，由 `Drop` 释放。
        Self(unsafe { CreateSolidBrush(COLORREF(colorref(Self::current_rgba()))) })
    }
}

impl Drop for ChatInputBrush {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: 句柄归 `ChatInputBrush` 独占。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

/// 按当前 DPI 为快捷聊天栏应用真圆角裁剪区域（与「呼叫喵星」同款 14px 逻辑圆角）。
pub(in crate::chat_input) unsafe fn apply_chat_round_region(
    hwnd: HWND,
    ow: i32,
    oh: i32,
    dpi: i32,
) {
    let r = scale_dpi(CHAT_CORNER_RADIUS, dpi).max(4);
    // SAFETY: `CreateRoundRectRgn` 创建的 HRGN 在 `SetWindowRgn` 成功后由系统接管。
    unsafe {
        let rgn = CreateRoundRectRgn(
            0,
            0,
            ow.saturating_add(1),
            oh.saturating_add(1),
            r * 2,
            r * 2,
        );
        if !rgn.is_invalid() && SetWindowRgn(hwnd, Some(rgn), true) == 0 {
            let _ = DeleteObject(HGDIOBJ(rgn.0));
        }
    }
}

/// 紧贴猫头上方（宠物逻辑画布 192×288 的气泡区下沿附近）落位，上方空间不足时放到猫下方。
pub(in crate::chat_input) fn place_near_anchor(
    anchor: Point,
    ow: i32,
    oh: i32,
    dpi: i32,
) -> (i32, i32) {
    let work = work_area_for_point(anchor.x, anchor.y);
    let pet_w = scale_dpi(192, dpi);
    let pet_h = scale_dpi(288, dpi);
    let cat_top = scale_dpi(96, dpi);
    let gap = scale_dpi(8, dpi);
    let raw_x = anchor.x.saturating_add((pet_w - ow) / 2);
    let above_head = anchor
        .y
        .saturating_add(cat_top)
        .saturating_sub(oh)
        .saturating_sub(gap);
    let raw_y = if above_head >= work.top + scale_dpi(8, dpi) {
        above_head
    } else {
        anchor.y.saturating_add(pet_h).saturating_add(gap)
    };
    clamp_to_work(raw_x, raw_y, ow, oh, work)
}
