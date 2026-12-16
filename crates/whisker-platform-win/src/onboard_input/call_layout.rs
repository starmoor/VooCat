//! 第三幕卡通铭牌与第四幕 80% 磨砂真圆角现代输入浮窗的布局几何与纯单测。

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

    /// 原生 `EDIT` 严格内缩于 10px 圆角输入框的纯直边内区（左右各留 14px、上下各留 7px），杜绝矩形边角外露。
    pub(super) const fn edit_inner(self) -> Self {
        Self::new(self.x + 14, self.y + 7, self.w - 28, self.h - 14)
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
pub(super) const NAME_SKIP_BTN: Rect2 = Rect2::new(10, 72, 84, 28);
pub(super) const NAME_OK_BTN: Rect2 = Rect2::new(102, 72, 84, 28);

/// 第三幕提示语与定名台词已由小猫头上卡通气泡承载，铭牌下方永不再显示方形原生 `hint_label`。
pub(super) const fn nameplate_shows_hint(_hint: &str) -> bool {
    false
}

/// 第四幕 80% 磨砂真圆角现代输入浮窗尺寸与单栏布局常量（宽 384px，逻辑圆角 14px）。
pub(super) const CALL_W: i32 = 384;
pub(super) const CALL_H_PRESET: i32 = 234;
pub(super) const CALL_H_CUSTOM: i32 = 276;
pub(super) const CALL_CORNER_RADIUS: i32 = 14;
pub(super) const CALL_INPUT_RADIUS: f32 = 10.0;

pub(super) const CALL_SPARK: UiRect = UiRect::new(20.0, 17.0, 14.0, 14.0);
pub(super) const CALL_TITLE: Rect2 = Rect2::new(40, 13, 240, 22);
pub(super) const CALL_SEG: Rect2 = Rect2::new(20, 44, 344, 28);

pub(super) const KEY_INPUT: Rect2 = Rect2::new(20, 82, 344, 34);
pub(super) const URL_INPUT: Rect2 = Rect2::new(20, 124, 344, 34);

/// 第四幕模型输入行（输入框 + 下拉选择按钮 + 「获取」按钮），在预设与自定义模式下均可见。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ModelRowLayout {
    pub(super) input: Rect2,
    pub(super) pick_btn: Rect2,
    pub(super) fetch_btn: Rect2,
}

pub(super) const fn model_row(custom: bool) -> ModelRowLayout {
    let y = if custom { 166 } else { 124 };
    ModelRowLayout {
        input: Rect2::new(20, y, 232, 34),
        pick_btn: Rect2::new(258, y + 2, 30, 30),
        fetch_btn: Rect2::new(294, y + 2, 70, 30),
    }
}

/// 第四幕随预设/自定义模式动态变化的底部区域布局。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CallFooterLayout {
    pub(super) hint: Rect2,
    pub(super) console_link: Rect2,
    pub(super) keep_btn: Rect2,
    pub(super) skip_btn: Rect2,
    pub(super) call_btn: Rect2,
}

pub(super) const fn call_footer(custom: bool) -> CallFooterLayout {
    let hint_y = if custom { 206 } else { 164 };
    let btn_y = hint_y + 24;
    CallFooterLayout {
        hint: Rect2::new(20, hint_y, 344, 18),
        console_link: Rect2::new(20, btn_y + 5, 96, 20),
        keep_btn: Rect2::new(138, btn_y, 68, 30),
        skip_btn: Rect2::new(214, btn_y, 78, 30),
        call_btn: Rect2::new(300, btn_y, 64, 30),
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
            let m = model_row(custom);
            let f = call_footer(custom);
            assert!(m.fetch_btn.right() <= CALL_W - 20);
            assert!(f.call_btn.right() <= CALL_W - 20);
            assert!(f.call_btn.bottom() <= total_h - 16);
            assert!(!overlaps(m.input, m.pick_btn));
            assert!(!overlaps(m.pick_btn, m.fetch_btn));
            assert!(!overlaps(f.console_link, f.keep_btn));
            assert!(!overlaps(f.keep_btn, f.skip_btn));
            assert!(!overlaps(f.skip_btn, f.call_btn));
            assert!(!overlaps(CALL_TITLE, CALL_SEG));
            assert!(!overlaps(CALL_SEG, KEY_INPUT));
            if custom {
                assert!(!overlaps(KEY_INPUT, URL_INPUT));
                assert!(!overlaps(URL_INPUT, m.input));
            } else {
                assert!(!overlaps(KEY_INPUT, m.input));
            }
            assert!(!overlaps(m.input, f.hint));
            assert!(!overlaps(f.hint, f.call_btn));
        }
    }

    #[test]
    fn call_input_inner_inset_clears_rounded_corners() {
        for outer in [
            KEY_INPUT,
            URL_INPUT,
            model_row(false).input,
            model_row(true).input,
        ] {
            let inner = outer.edit_inner();
            assert!(inner.x - outer.x >= 12);
            assert!(outer.right() - inner.right() >= 12);
            assert!(inner.y - outer.y >= 6);
            assert!(outer.bottom() - inner.bottom() >= 6);
            assert!(inner.w > 200 && inner.h >= 18);
        }
    }

    #[test]
    fn nameplate_never_shows_duplicate_hint_box() {
        for msg in ["", "点铭牌开始刻", "橘子……是我吗？", "铭牌刻不下了"] {
            assert!(!nameplate_shows_hint(msg));
        }
        assert!(!overlaps(NAME_SKIP_BTN, NAME_OK_BTN));
        assert!(NAME_OK_BTN.right() <= NAME_W - 8);
        assert!(NAME_OK_BTN.bottom() <= NAME_H - 6);
    }
}
