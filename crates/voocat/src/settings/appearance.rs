//! 外观偏好辅助：气泡微边框皮肤（`bubble_skin`）与全局 UI 主题预设（`ui_theme`）的规范化校验。

use whisker_render::BubbleSkin;

/// 默认气泡皮肤键名（与既有纯白云朵气泡 0-diff）。
pub const DEFAULT_BUBBLE_SKIN: &str = "default";

/// 默认深夜月光柔化开关（默认关闭，严格保证 0-diff）。
pub const DEFAULT_MOONLIGHT_TINT: bool = false;

/// 默认全局 UI 主题预设键名（跟随系统，严格兼容既有 Sequoia 深浅外观）。
pub const DEFAULT_UI_THEME: &str = "system";

pub(super) fn default_bubble_skin() -> String {
    DEFAULT_BUBBLE_SKIN.to_string()
}

pub(super) const fn default_moonlight_tint() -> bool {
    DEFAULT_MOONLIGHT_TINT
}

pub(super) fn default_ui_theme() -> String {
    DEFAULT_UI_THEME.to_string()
}

/// 严格规范化解析持久化气泡皮肤键名：`default | warm-note | starlight`。
pub fn parse_bubble_skin_setting(raw: &str) -> Option<BubbleSkin> {
    match raw.trim() {
        "default" => Some(BubbleSkin::Default),
        "warm-note" => Some(BubbleSkin::WarmNote),
        "starlight" => Some(BubbleSkin::Starlight),
        _ => None,
    }
}

/// 严格规范化解析持久化全局 UI 主题规格键名（支持正交组合并完全兼容既有 5 个键名）。
pub fn parse_ui_theme_setting(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "system" => Some("system"),
        "light" => Some("light"),
        "dark" => Some("dark"),
        "cute-system" => Some("cute-system"),
        "warm-paper" | "cute-light" => Some("warm-paper"),
        "cute-dark" => Some("cute-dark"),
        "midnight-system" => Some("midnight-system"),
        "midnight-light" => Some("midnight-light"),
        "midnight" | "midnight-dark" => Some("midnight"),
        _ => None,
    }
}

/// 校验并规范化 `bubble_skin` 字符串，非法值返回指定 `io::ErrorKind`。
pub(super) fn normalize_bubble_skin_or_err(
    raw: &str,
    kind: std::io::ErrorKind,
    prefix: &str,
) -> std::io::Result<String> {
    parse_bubble_skin_setting(raw)
        .ok_or_else(|| {
            std::io::Error::new(
                kind,
                format!("{prefix}bubble_skin 只认 default|warm-note|starlight：{raw}"),
            )
        })
        .map(|s| s.as_str().to_string())
}

/// 校验并规范化 `ui_theme` 字符串，非法值返回指定 `io::ErrorKind`。
pub(super) fn normalize_ui_theme_or_err(
    raw: &str,
    kind: std::io::ErrorKind,
    prefix: &str,
) -> std::io::Result<String> {
    parse_ui_theme_setting(raw)
        .ok_or_else(|| {
            std::io::Error::new(
                kind,
                format!(
                    "{prefix}ui_theme 只认 system|light|dark|warm-paper|cute-system|cute-dark|midnight|midnight-system|midnight-light：{raw}"
                ),
            )
        })
        .map(str::to_string)
}
