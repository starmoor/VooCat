//! 第四幕 macOS 15 Sequoia Sheet 双栏布局几何与纯单测。

use whisker_render::ui::{InputSpec, UiRect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rect2 {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
}

impl Rect2 {
    pub(super) const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    #[cfg(test)]
    const fn right(self) -> i32 {
        self.x + self.w
    }

    #[cfg(test)]
    const fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub(super) const fn edit_inner(self) -> Self {
        Self::new(self.x + 8, self.y + 6, self.w - 16, self.h - 12)
    }

    pub(super) const fn to_input(self, focused: bool) -> InputSpec {
        InputSpec::new(
            self.x as f32,
            self.y as f32,
            self.w as f32,
            self.h as f32,
            focused,
            true,
        )
    }
}

/// 第三幕铭牌布局常量：透明色键抠像，底部双卡通贴纸按钮留足 2px 底部 3D 阴影厚度。
pub(super) const NAME_W: i32 = 196;
pub(super) const NAME_H: i32 = 108;
pub(super) const NAME_IME_ANCHOR: Rect2 = Rect2::new(96, 52, 2, 18);
pub(super) const NAME_HINT_RECT: Rect2 = Rect2::new(10, 50, 176, 16);
pub(super) const NAME_SKIP_BTN: Rect2 = Rect2::new(10, 72, 84, 28);
pub(super) const NAME_OK_BTN: Rect2 = Rect2::new(102, 72, 84, 28);

/// 第四幕 macOS 15 Sequoia Sheet 尺寸与双栏布局常量（宽 468px，左右外边距 24px）。
pub(super) const CALL_W: i32 = 468;
pub(super) const CALL_H_PRESET: i32 = 264;
pub(super) const CALL_H_CUSTOM: i32 = 322;

pub(super) const CALL_BADGE: UiRect = UiRect::new(24.0, 24.0, 56.0, 56.0);
pub(super) const CALL_TITLE: Rect2 = Rect2::new(100, 22, 344, 24);
pub(super) const CALL_SUBTITLE: Rect2 = Rect2::new(100, 48, 344, 34);
pub(super) const CALL_SEG: Rect2 = Rect2::new(100, 90, 344, 28);

pub(super) const KEY_LABEL: Rect2 = Rect2::new(100, 135, 40, 20);
pub(super) const KEY_INPUT: Rect2 = Rect2::new(144, 130, 300, 30);
pub(super) const URL_LABEL: Rect2 = Rect2::new(100, 175, 40, 20);
pub(super) const URL_INPUT: Rect2 = Rect2::new(144, 170, 300, 30);
pub(super) const MODEL_LABEL: Rect2 = Rect2::new(100, 215, 40, 20);
pub(super) const MODEL_INPUT: Rect2 = Rect2::new(144, 210, 300, 30);

pub(super) const CONSOLE_LINK: Rect2 = Rect2::new(100, 168, 224, 20);

/// 第四幕随预设/自定义模式动态变化的底部区域布局。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CallFooterLayout {
    pub(super) hint: Rect2,
    pub(super) keep_btn: Rect2,
    pub(super) skip_btn: Rect2,
    pub(super) call_btn: Rect2,
}

pub(super) const fn call_footer(custom: bool) -> CallFooterLayout {
    let hint_y = if custom { 248 } else { 190 };
    let btn_y = hint_y + 26;
    CallFooterLayout {
        hint: Rect2::new(100, hint_y, 344, 18),
        keep_btn: Rect2::new(196, btn_y, 72, 28),
        skip_btn: Rect2::new(276, btn_y, 84, 28),
        call_btn: Rect2::new(368, btn_y, 76, 28),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlaps(a: Rect2, b: Rect2) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    #[test]
    fn call_preset_and_custom_layouts_fit_without_overlap() {
        for (custom, total_h) in [(false, CALL_H_PRESET), (true, CALL_H_CUSTOM)] {
            let f = call_footer(custom);
            assert!(f.call_btn.right() <= CALL_W - 24);
            assert!(f.call_btn.bottom() <= total_h - 20);
            assert!(!overlaps(f.keep_btn, f.skip_btn));
            assert!(!overlaps(f.skip_btn, f.call_btn));
            assert!(!overlaps(CALL_TITLE, CALL_SUBTITLE));
            assert!(!overlaps(CALL_SUBTITLE, CALL_SEG));
            assert!(!overlaps(CALL_SEG, KEY_INPUT));
            if custom {
                assert!(!overlaps(KEY_INPUT, URL_INPUT));
                assert!(!overlaps(URL_INPUT, MODEL_INPUT));
                assert!(!overlaps(MODEL_INPUT, f.hint));
            } else {
                assert!(!overlaps(KEY_INPUT, CONSOLE_LINK));
                assert!(!overlaps(CONSOLE_LINK, f.hint));
            }
            assert!(!overlaps(f.hint, f.call_btn));
        }
    }

    #[test]
    fn nameplate_cartoon_buttons_fit_inside_window() {
        assert!(!overlaps(NAME_SKIP_BTN, NAME_OK_BTN));
        assert!(NAME_OK_BTN.right() <= NAME_W - 8);
        assert!(NAME_OK_BTN.bottom() <= NAME_H - 6);
    }
}
