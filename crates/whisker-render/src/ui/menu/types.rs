//! 弹出菜单外观参数 `MenuStyle`、菜单项结构 `MenuItem`、一级列表解析 `parse_items` 与二级树解析 `parse_menu_tree`。

use super::{
    DEFAULT_BG_ALPHA, DEFAULT_FONT_SIZE, DEFAULT_ITEM_H_RATIO, MAX_FONT_SIZE, MAX_ITEM_H_RATIO,
    MIN_FONT_SIZE, MIN_ITEM_H_RATIO,
};

/// 弹出菜单运行时渲染外观参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuStyle {
    /// 底板纯 alpha 不透明度（0..=255，默认 204，即 80%）。
    pub bg_alpha: u8,
    /// 菜单文字逻辑字号（默认 17.0，行高与分隔线高度随字号等比联动）。
    pub font_size: f32,
    /// 行高与字号的比例系数（默认 1.46；苹方等高 ascent 字体可收紧以减少上下留白）。
    pub item_h_ratio: f32,
    /// 菜单项文字垂直偏移（逻辑 px，默认 `0.0`，正值下移、负值上移，用于精细对准视觉中心）。
    pub text_y_offset: f32,
}

impl Default for MenuStyle {
    fn default() -> Self {
        Self {
            bg_alpha: DEFAULT_BG_ALPHA,
            font_size: DEFAULT_FONT_SIZE,
            item_h_ratio: DEFAULT_ITEM_H_RATIO,
            text_y_offset: 0.0,
        }
    }
}

impl MenuStyle {
    /// 规范化字号、行高比例与垂直偏移到有限安全区间，防止异常值撑爆菜单尺寸。
    pub fn sanitized(self) -> Self {
        let font_size = if self.font_size.is_finite() && self.font_size > 0.0 {
            self.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
        } else {
            DEFAULT_FONT_SIZE
        };
        let item_h_ratio = if self.item_h_ratio.is_finite() && self.item_h_ratio > 0.0 {
            self.item_h_ratio.clamp(MIN_ITEM_H_RATIO, MAX_ITEM_H_RATIO)
        } else {
            DEFAULT_ITEM_H_RATIO
        };
        let text_y_offset = if self.text_y_offset.is_finite() {
            self.text_y_offset.clamp(-4.0, 4.0)
        } else {
            0.0
        };
        Self {
            bg_alpha: self.bg_alpha,
            font_size,
            item_h_ratio,
            text_y_offset,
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
    pub has_submenu: bool,
}

/// 解析单条菜单文案（`"-"` 分隔线、`"[x] "` 勾选前缀、`"!"` 禁用信息行）。
pub fn parse_single_item<'a>(raw: &'a str) -> MenuItem<'a> {
    if raw == "-" {
        MenuItem {
            label: "",
            checked: false,
            separator: true,
            enabled: false,
            has_submenu: false,
        }
    } else if let Some(label) = raw.strip_prefix("[x] ") {
        MenuItem {
            label,
            checked: true,
            separator: false,
            enabled: true,
            has_submenu: false,
        }
    } else if let Some(label) = raw.strip_prefix('!') {
        MenuItem {
            label,
            checked: false,
            separator: false,
            enabled: false,
            has_submenu: false,
        }
    } else {
        MenuItem {
            label: raw,
            checked: false,
            separator: false,
            enabled: true,
            has_submenu: false,
        }
    }
}

/// 将 `Surface::popup_menu` 约定字符串列表解析为一级菜单项。
pub fn parse_items<'a>(raw: &'a [&'a str]) -> Vec<MenuItem<'a>> {
    raw.iter().map(|item| parse_single_item(item)).collect()
}

/// 二级弹出菜单树：连续共享 `"父项\t子项"` 前缀的条目自动折叠为一个带 `›` 的二级分组，同时保留每个叶子项在原切片中的下标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuTree<'a> {
    pub root_items: Vec<MenuItem<'a>>,
    pub root_raw_indices: Vec<Option<usize>>,
    pub submenus: Vec<Option<Vec<(MenuItem<'a>, usize)>>>,
}

/// 将含可选 `"父项\t子项"` 语法的平铺字符串切片解析为二级菜单树。
pub fn parse_menu_tree<'a>(raw: &'a [&'a str]) -> MenuTree<'a> {
    let mut root_items: Vec<MenuItem<'a>> = Vec::with_capacity(raw.len());
    let mut root_raw_indices: Vec<Option<usize>> = Vec::with_capacity(raw.len());
    let mut submenus: Vec<Option<Vec<(MenuItem<'a>, usize)>>> = Vec::with_capacity(raw.len());

    for (raw_idx, &entry) in raw.iter().enumerate() {
        if let Some((group, child_raw)) = entry.split_once('\t') {
            let child_item = parse_single_item(child_raw);
            let same_group = root_items
                .last()
                .is_some_and(|last| last.has_submenu && last.label == group);
            if same_group && let Some(Some(children)) = submenus.last_mut() {
                children.push((child_item, raw_idx));
                continue;
            }
            root_items.push(MenuItem {
                label: group,
                checked: false,
                separator: false,
                enabled: true,
                has_submenu: true,
            });
            root_raw_indices.push(None);
            submenus.push(Some(vec![(child_item, raw_idx)]));
        } else {
            let item = parse_single_item(entry);
            root_items.push(item);
            root_raw_indices.push(item.enabled.then_some(raw_idx));
            submenus.push(None);
        }
    }

    MenuTree {
        root_items,
        root_raw_indices,
        submenus,
    }
}
