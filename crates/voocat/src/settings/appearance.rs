//! 外观外观偏好辅助：气泡微边框皮肤（`bubble_skin`）的规范化校验、循环切换与菜单文案映射。

use whisker_render::BubbleSkin;

/// 默认气泡皮肤键名（与既有纯白云朵气泡 0-diff）。
pub const DEFAULT_BUBBLE_SKIN: &str = "default";

/// 默认深夜月光柔化开关（默认关闭，严格保证 0-diff）。
pub const DEFAULT_MOONLIGHT_TINT: bool = false;

pub(super) fn default_bubble_skin() -> String {
    DEFAULT_BUBBLE_SKIN.to_string()
}

pub(super) const fn default_moonlight_tint() -> bool {
    DEFAULT_MOONLIGHT_TINT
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

/// 按 `默认 → 暖杏便签 → 星夜微光 → 默认` 顺序循环切换气泡皮肤。
pub const fn next_bubble_skin(cur: BubbleSkin) -> BubbleSkin {
    match cur {
        BubbleSkin::Default => BubbleSkin::WarmNote,
        BubbleSkin::WarmNote => BubbleSkin::Starlight,
        BubbleSkin::Starlight => BubbleSkin::Default,
    }
}

/// 将气泡皮肤枚举映射为右键菜单项短文案。
pub const fn bubble_skin_menu_label(kind: BubbleSkin) -> &'static str {
    match kind {
        BubbleSkin::Default => "云朵默认",
        BubbleSkin::WarmNote => "暖杏便签",
        BubbleSkin::Starlight => "星夜微光",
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
