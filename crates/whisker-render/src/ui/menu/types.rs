//! 弹出菜单外观参数 `MenuStyle`、菜单项结构 `MenuItem` 与字符串解析函数 `parse_items`。

use super::{DEFAULT_BG_ALPHA, DEFAULT_FONT_SIZE, MAX_FONT_SIZE, MIN_FONT_SIZE};

/// 弹出菜单运行时渲染外观参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuStyle {
    /// 底板纯 alpha 不透明度（0..=255，默认 204，即 80%）。
    pub bg_alpha: u8,
    /// 菜单文字逻辑字号（默认 17.0，行高与分隔线高度随字号等比联动）。
    pub font_size: f32,
}

impl Default for MenuStyle {
    fn default() -> Self {
        Self {
            bg_alpha: DEFAULT_BG_ALPHA,
            font_size: DEFAULT_FONT_SIZE,
        }
    }
}

impl MenuStyle {
    /// 规范化字号到有限安全区间，防止异常值撑爆菜单尺寸。
    pub fn sanitized(self) -> Self {
        let font_size = if self.font_size.is_finite() && self.font_size > 0.0 {
            self.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
        } else {
            DEFAULT_FONT_SIZE
        };
        Self {
            bg_alpha: self.bg_alpha,
            font_size,
        }
    }
}

/// 解析后的菜单项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuItem<'a> {
    pub label: &'a str,
    pub checked: bool,
    pub separator: bool,
    pub enabled: bool,
}

/// 将 `Surface::popup_menu` 约定字符串列表解析为菜单项（`"-"` 分隔线、`"[x] "` 勾选前缀）。
pub fn parse_items<'a>(raw: &'a [&'a str]) -> Vec<MenuItem<'a>> {
    raw.iter()
        .map(|item| {
            if *item == "-" {
                MenuItem {
                    label: "",
                    checked: false,
                    separator: true,
                    enabled: false,
                }
            } else if let Some(label) = item.strip_prefix("[x] ") {
                MenuItem {
                    label,
                    checked: true,
                    separator: false,
                    enabled: true,
                }
            } else {
                MenuItem {
                    label: item,
                    checked: false,
                    separator: false,
                    enabled: true,
                }
            }
        })
        .collect()
}
