//! Windows UI 双套字体适配与实时切换：检测到苹方启用「苹方 500 专属比例」，缺失时回退「微软雅黑 500 比例」。
//! 统一校准 Win32 面板字号、右键自绘菜单字号与行高留白比例，支持配置持久化跨重启保留。
//! 子模块导航：自定义字体扫描与私有加载 `custom`、偏好持久化 `prefs`、注册表扫描与族名匹配 `registry`。

use std::{cell::RefCell, path::PathBuf};

use whisker_render::{text::Font, ui::menu::MenuStyle};
use windows::Win32::Graphics::Gdi::{FR_PRIVATE, RemoveFontResourceExW};
use windows::core::PCWSTR;

use super::sfnt;

mod custom;
mod prefs;
mod registry;
pub(crate) use prefs::FontPrefs;

use custom::{apply_custom_paths, list_custom_choices, open_menu_font, try_load_custom_pingfang};
use registry::{
    PINGFANG_DEFAULT_WEIGHT, enum_installed_families, resolve_gdi_face, synthetic_embolden,
};

/// 默认 Windows UI 字体族名（缺失苹方时的强制回退目标）。
pub(crate) const DEFAULT_FACE: &str = "Microsoft YaHei UI";
/// 默认字重（500 中等，兼顾苹方 500 与微软雅黑 500 清晰度）。
pub(crate) const DEFAULT_WEIGHT: u16 = 500;

const PINGFANG_SYSTEM_FAMILY: &str = "PingFang SC";
/// 仅列出具备完整中文字形的常用 Windows 系统字体（排除无中文的 Segoe UI 避免方框）。
const COMMON_SYSTEM_FACES: [&str; 5] = [
    "Microsoft YaHei UI",
    "PingFang SC",
    "Microsoft YaHei",
    "DengXian",
    "SimHei",
];

/// 按字体族校准的 UI 排版比例套件（同时覆盖 Win32 面板、右键菜单与下拉框列表）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FontProfile {
    /// 面板正文字号（GDI 逻辑 px）。
    pub(crate) body_pt: i32,
    /// 面板辅助/小字号（GDI 逻辑 px）。
    pub(crate) small_pt: i32,
    /// 右键弹出菜单逻辑字号（ab_glyph PxScale）。
    pub(crate) menu_font_size: f32,
    /// 右键弹出菜单行高比例系数（`item_h = font_size * ratio`）。
    pub(crate) menu_item_h_ratio: f32,
    /// 下拉框弹出列表逻辑字号（ab_glyph PxScale）。
    pub(crate) dropdown_font_size: f32,
    /// 下拉框弹出列表行高比例系数。
    pub(crate) dropdown_item_h_ratio: f32,
}

/// 私人模式：苹方 500 专属比例（实测校准：正文 15px、右键菜单 18.0px × 1.32 行高）。
const PINGFANG_PROFILE: FontProfile = FontProfile {
    body_pt: 15,
    small_pt: 13,
    menu_font_size: 18.0,
    menu_item_h_ratio: 1.32,
    dropdown_font_size: 16.5,
    dropdown_item_h_ratio: 1.36,
};

/// 公开/回退模式：微软雅黑 500 默认比例（保持已验证协调的面板与右键菜单比例）。
const YAHEI_PROFILE: FontProfile = FontProfile {
    body_pt: 13,
    small_pt: 12,
    menu_font_size: 17.0,
    menu_item_h_ratio: 1.46,
    dropdown_font_size: 15.0,
    dropdown_item_h_ratio: 1.46,
};

/// 可供设置面板选择的字体来源。
#[derive(Debug, Clone)]
pub(crate) enum FontSource {
    Custom(Vec<PathBuf>),
    System(String),
}

/// 单个字体候选项（用于设置面板实时切换）。
#[derive(Debug, Clone)]
pub(crate) struct FontChoice {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) source: FontSource,
}

pub(super) struct PrivateFontGuard {
    wide_paths: Vec<Vec<u16>>,
}

impl Drop for PrivateFontGuard {
    fn drop(&mut self) {
        // SAFETY: 仅卸载本结构体曾通过 `AddFontResourceExW(..., FR_PRIVATE, None)` 成功注册的路径。
        for wide_path in &self.wide_paths {
            unsafe {
                let _ = RemoveFontResourceExW(PCWSTR(wide_path.as_ptr()), FR_PRIVATE.0, None);
            }
        }
    }
}

struct FontManager {
    active_key: String,
    active_source: FontSource,
    active_face: String,
    active_weight: u16,
    /// 用户是否手动选择过字体族（用于区分自动默认与持久化覆盖）。
    custom_font_selected: bool,
    /// 用户是否手动修改过字重。
    custom_weight_selected: bool,
    /// 用户手动指定的正文字号（逻辑 px，12..=18）；`None` 表示按当前字体族自动推荐。
    active_body_pt: Option<i32>,
    /// 用户手动指定的右键菜单逻辑字号；`None` 表示按当前字体套件自动联动。
    menu_font_size_override: Option<f32>,
    /// 用户手动指定的右键菜单行高比例系数；`None` 表示按当前字体套件自动推荐。
    menu_item_ratio_override: Option<f32>,
    /// 用户手动指定的右键菜单文字垂直微调偏移（逻辑 px，-2.0..=2.0）。
    menu_text_y_offset: f32,
    /// 用户手动指定的右键菜单合成微粗强度（`None` 表示跟随自动策略，如 0.18 可模拟视觉 450）。
    menu_embolden_override: Option<f32>,
    /// 自绘菜单单文件字体缺少对应字重时的克制合成加粗强度（`0.0..=1.0`）。
    menu_embolden: f32,
    /// 自绘菜单使用的字体缓存；`None` 表示尚未惰性加载。
    menu_font: Option<Option<Font>>,
    private_guard: Option<PrivateFontGuard>,
}

impl Default for FontManager {
    fn default() -> Self {
        Self {
            active_key: format!("sys:{}", DEFAULT_FACE.to_ascii_lowercase()),
            active_source: FontSource::System(DEFAULT_FACE.to_string()),
            active_face: DEFAULT_FACE.to_string(),
            active_weight: DEFAULT_WEIGHT,
            custom_font_selected: false,
            custom_weight_selected: false,
            active_body_pt: None,
            menu_font_size_override: None,
            menu_item_ratio_override: None,
            menu_text_y_offset: 0.0,
            menu_embolden_override: None,
            menu_embolden: 0.0,
            menu_font: None,
            private_guard: None,
        }
    }
}

thread_local! {
    static FONT_MGR: RefCell<FontManager> = RefCell::new(FontManager::default());
}

fn read_mgr<R>(f: impl FnOnce(&FontManager) -> R) -> Option<R> {
    FONT_MGR
        .try_with(|c| c.try_borrow().ok().map(|m| f(&m)))
        .ok()
        .flatten()
}

/// 返回当前生效的 Win32 GDI 字体族名。
pub(crate) fn active_face() -> String {
    read_mgr(|m| m.active_face.clone()).unwrap_or_else(|| DEFAULT_FACE.to_string())
}

/// 返回当前生效的字体候选项键名。
pub(crate) fn active_key() -> String {
    read_mgr(|m| m.active_key.clone())
        .unwrap_or_else(|| format!("sys:{}", DEFAULT_FACE.to_ascii_lowercase()))
}

/// 返回当前生效的 UI 字重（300..=700）。
pub(crate) fn active_weight() -> u16 {
    read_mgr(|m| m.active_weight).unwrap_or(DEFAULT_WEIGHT)
}

/// 返回用户手动指定的正文字号（`None` 表示自动）。
pub(crate) fn active_body_pt() -> Option<i32> {
    read_mgr(|m| m.active_body_pt).flatten()
}

/// 按字体族返回对应的排版比例套件（苹方走专属补偿套件，其余走微软雅黑基准套件）。
pub(crate) fn profile_for_face(face: &str) -> FontProfile {
    let lower = face.to_ascii_lowercase();
    if lower.contains("pingfang") || face.contains("苹方") {
        PINGFANG_PROFILE
    } else {
        YAHEI_PROFILE
    }
}

/// 返回当前生效字体对应的排版比例套件。
pub(crate) fn active_profile() -> FontProfile {
    profile_for_face(&active_face())
}

/// 返回当前实际生效的 UI 正文字号（逻辑 px）。
pub(crate) fn effective_body_pt() -> i32 {
    active_body_pt().unwrap_or_else(|| active_profile().body_pt)
}

/// 返回当前实际生效的 UI 小字/说明字号（逻辑 px）。
pub(crate) fn effective_small_pt() -> i32 {
    let p = active_profile();
    match active_body_pt() {
        Some(body) => (body - (p.body_pt - p.small_pt)).max(11),
        None => p.small_pt,
    }
}

/// 返回用户手动指定的右键菜单字号（`None` 为自动）。
pub(crate) fn active_menu_font_size() -> Option<f32> {
    read_mgr(|m| m.menu_font_size_override).flatten()
}

/// 返回用户手动指定的右键菜单行高比例（`None` 为自动）。
pub(crate) fn active_menu_item_ratio() -> Option<f32> {
    read_mgr(|m| m.menu_item_ratio_override).flatten()
}

/// 返回右键菜单文字垂直微调偏移（逻辑 px）。
pub(crate) fn active_menu_text_y_offset() -> f32 {
    read_mgr(|m| m.menu_text_y_offset).unwrap_or(0.0)
}

/// 返回用户手动指定的右键菜单微粗覆写值（`None` 为自动）。
pub(crate) fn active_menu_embolden_override() -> Option<f32> {
    read_mgr(|m| m.menu_embolden_override).flatten()
}

/// 设置右键菜单字号覆写（`None` 为自动）。
pub(crate) fn set_menu_font_size(size: Option<f32>) {
    let val = size.map(|v| v.clamp(13.0, 22.0));
    let _ = FONT_MGR.try_with(|c| {
        if let Ok(mut m) = c.try_borrow_mut() {
            m.menu_font_size_override = val;
        }
    });
}

/// 设置右键菜单行高比例覆写（`None` 为自动）。
pub(crate) fn set_menu_item_ratio(ratio: Option<f32>) {
    let val = ratio.map(|v| v.clamp(1.22, 1.80));
    let _ = FONT_MGR.try_with(|c| {
        if let Ok(mut m) = c.try_borrow_mut() {
            m.menu_item_ratio_override = val;
        }
    });
}

/// 设置右键菜单文字垂直微调偏移（逻辑 px，-2.0..=2.0）。
pub(crate) fn set_menu_text_y_offset(offset: f32) {
    let val = if offset.is_finite() {
        offset.clamp(-2.0, 2.0)
    } else {
        0.0
    };
    let _ = FONT_MGR.try_with(|c| {
        if let Ok(mut m) = c.try_borrow_mut() {
            m.menu_text_y_offset = val;
        }
    });
}

/// 设置右键菜单微粗覆写（`None` 为自动，如 `Some(0.18)` 可在 400 字面上模拟视觉 450）。
pub(crate) fn set_menu_embolden_override(embolden: Option<f32>) {
    let val = embolden.map(|v| v.clamp(0.0, 1.0));
    let _ = FONT_MGR.try_with(|c| {
        if let Ok(mut m) = c.try_borrow_mut() {
            m.menu_embolden_override = val;
        }
    });
}

/// 返回自动字重策略下的菜单微粗值（不含手动覆写，供界面展示「自动（x.xx）」）。
pub(crate) fn auto_menu_embolden() -> f32 {
    read_mgr(|m| m.menu_embolden).unwrap_or(0.0)
}

/// 返回自动策略下的右键菜单逻辑字号（不含手动菜单字号覆写，供界面展示「自动（xx.xpx）」）。
pub(crate) fn auto_menu_font_size() -> f32 {
    let p = active_profile();
    let delta = (effective_body_pt() - p.body_pt) as f32;
    (p.menu_font_size + delta).clamp(13.0, 22.0)
}

/// 计算右键弹出菜单的字号、行高比例与垂直偏移（自动适配当前字体套件，优先采用手动微调值）。
pub(crate) fn context_menu_style() -> MenuStyle {
    let p = active_profile();
    let font_size = active_menu_font_size().unwrap_or_else(auto_menu_font_size);
    let item_h_ratio = active_menu_item_ratio().unwrap_or(p.menu_item_h_ratio);
    MenuStyle {
        font_size,
        item_h_ratio,
        text_y_offset: active_menu_text_y_offset(),
        ..MenuStyle::default()
    }
}

/// 计算自绘下拉框弹出列表的字号与行高比例（与触发器字号保持视觉一致）。
pub(crate) fn dropdown_menu_style() -> MenuStyle {
    let p = active_profile();
    let delta = (effective_body_pt() - p.body_pt) as f32;
    MenuStyle {
        font_size: (p.dropdown_font_size + delta).clamp(12.0, 20.0),
        item_h_ratio: p.dropdown_item_h_ratio,
        text_y_offset: active_menu_text_y_offset(),
        ..MenuStyle::default()
    }
}

/// 返回自绘弹出菜单当前应使用的克制合成加粗强度（优先采用手动覆写，否则走自动字重策略）。
pub(crate) fn menu_embolden() -> f32 {
    read_mgr(|m| m.menu_embolden_override.unwrap_or(m.menu_embolden)).unwrap_or(0.0)
}

/// 导出当前字体与右键菜单微调偏好快照（用于设置面板取消回滚与落盘持久化）。
pub(crate) fn export_prefs() -> FontPrefs {
    read_mgr(|m| FontPrefs {
        font_key: m.custom_font_selected.then(|| m.active_key.clone()),
        weight: m.custom_weight_selected.then_some(m.active_weight),
        body_pt: m.active_body_pt,
        menu_font_size: m.menu_font_size_override,
        menu_item_ratio: m.menu_item_ratio_override,
        menu_text_y_offset: m.menu_text_y_offset,
        menu_embolden: m.menu_embolden_override,
    })
    .unwrap_or_default()
}

/// 将当前字体与右键菜单微调偏好持久化到 `<数据根>/config/ui_font.conf`。
pub(crate) fn save_prefs() {
    let prefs = export_prefs();
    prefs::save_prefs_file(&prefs);
}

/// 恢复并应用一份字体偏好快照（用于启动加载或设置面板取消回滚）。
pub(crate) fn apply_prefs(prefs: &FontPrefs) {
    let _ = FONT_MGR.try_with(|cell| {
        if let Ok(mut mgr) = cell.try_borrow_mut() {
            mgr.custom_font_selected = prefs.font_key.is_some();
            mgr.custom_weight_selected = prefs.weight.is_some();
            mgr.active_body_pt = prefs.body_pt;
            mgr.menu_font_size_override = prefs.menu_font_size;
            mgr.menu_item_ratio_override = prefs.menu_item_ratio;
            mgr.menu_text_y_offset = prefs.menu_text_y_offset;
            mgr.menu_embolden_override = prefs.menu_embolden;
        }
    });
    if let Some(key) = &prefs.font_key {
        let choices = list_choices();
        if let Some(choice) = choices.iter().find(|c| c.key == *key) {
            let w = prefs.weight.unwrap_or(DEFAULT_WEIGHT);
            let _ = select_choice_inner(choice, w, true, prefs.weight.is_some());
            return;
        }
    }
    init_default_base();
    if let Some(w) = prefs.weight {
        set_weight(w);
    } else {
        super::broadcast_appearance_change(true);
    }
}

/// 生成便于跨屏幕记录与回传的参数快照文本。
pub(crate) fn format_tuning_snapshot(dpi: i32) -> String {
    let face = active_face();
    let weight = active_weight();
    let body_pt = effective_body_pt();
    let st = context_menu_style();
    let item_h = (st.font_size * st.item_h_ratio).round().clamp(18.0, 32.0);
    let embolden = menu_embolden();
    let scale_pct = ((dpi.max(96) as f32 / 96.0) * 100.0).round() as i32;
    format!(
        "face={face} | weight={weight} | body_pt={body_pt} | menu_font={:.1} | item_h_ratio={:.2} (row={:.0}px) | text_y_offset={:+.1} | menu_embolden={:.2} | dpi={dpi} ({scale_pct}%)",
        st.font_size, st.item_h_ratio, item_h, st.text_y_offset, embolden
    )
}

/// 枚举可供实时切换的全部字体：本地 `fonts/` 字体优先，其次为已安装的常用系统字体。
pub(crate) fn list_choices() -> Vec<FontChoice> {
    let mut out = list_custom_choices();
    let installed = enum_installed_families();
    for face in COMMON_SYSTEM_FACES {
        if let Some(resolved) = resolve_gdi_face(&installed, face) {
            let key = format!("sys:{}", resolved.to_ascii_lowercase());
            if !out.iter().any(|c| c.key == key) {
                out.push(FontChoice {
                    key,
                    label: format!("{resolved} [系统]"),
                    source: FontSource::System(resolved),
                });
            }
        }
    }
    out
}

/// 使用当前缓存的菜单字体执行回调；若尚未加载则先在无借用下惰性加载，再以共享只读借用执行回调。
pub(crate) fn with_menu_font<R>(f: impl FnOnce(&Font) -> R) -> Option<R> {
    FONT_MGR
        .try_with(|cell| {
            if cell.try_borrow().ok()?.menu_font.is_none() {
                let loaded = Font::load_system().ok();
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    guard.menu_font.get_or_insert(loaded);
                }
            }
            let guard = cell.try_borrow().ok()?;
            guard.menu_font.as_ref()?.as_ref().map(f)
        })
        .ok()
        .flatten()
}

fn init_default_base() {
    if !try_load_custom_pingfang()
        && !try_load_system_face(PINGFANG_SYSTEM_FAMILY, PINGFANG_DEFAULT_WEIGHT)
    {
        let _ = try_load_system_face(DEFAULT_FACE, DEFAULT_WEIGHT);
    }
}

/// 启动时按双套适配策略加载 UI 字体（苹方 500 → 微软雅黑 500），若存在已保存偏好则自动恢复。
pub(crate) fn init_default() {
    init_default_base();
    if let Some(saved) = prefs::load_prefs()
        && !saved.is_default()
    {
        apply_prefs(&saved);
    }
}

fn select_choice_inner(
    choice: &FontChoice,
    weight: u16,
    mark_custom_font: bool,
    mark_custom_weight: bool,
) -> bool {
    let weight = weight.clamp(300, 700);
    let ok = match &choice.source {
        FontSource::Custom(paths) => apply_custom_paths(paths, choice.key.clone(), weight),
        FontSource::System(face) => try_load_system_face(face, weight),
    };
    if ok {
        let _ = FONT_MGR.try_with(|cell| {
            if let Ok(mut mgr) = cell.try_borrow_mut() {
                mgr.custom_font_selected = mark_custom_font;
                if mark_custom_weight {
                    mgr.custom_weight_selected = true;
                }
            }
        });
    }
    ok
}

/// 切换指定字体候选项并按给定字重立即刷新全应用 UI。
pub(crate) fn select_choice(choice: &FontChoice, weight: u16) -> bool {
    select_choice_inner(choice, weight, true, false)
}

/// 调整当前 UI 正文字号（`None` 为自动，否则限制在 `12..=18`），立即刷新全应用 UI。
pub(crate) fn set_body_pt(pt: Option<i32>) {
    let clamped = pt.map(|v| v.clamp(12, 18));
    let _ = FONT_MGR.try_with(|cell| {
        if let Ok(mut mgr) = cell.try_borrow_mut() {
            mgr.active_body_pt = clamped;
        }
    });
    super::broadcast_appearance_change(true);
}

/// 调整当前 UI 字重（300..=700）并重新匹配当前字体来源（对 TTC 同步切换字面索引），立即刷新全应用 UI。
pub(crate) fn set_weight(weight: u16) {
    let weight = weight.clamp(300, 700);
    let _ = FONT_MGR.try_with(|cell| {
        if let Ok(mut mgr) = cell.try_borrow_mut() {
            mgr.custom_weight_selected = true;
        }
    });
    let Some((key, source)) = read_mgr(|m| (m.active_key.clone(), m.active_source.clone())) else {
        return;
    };
    let ok = match source {
        FontSource::Custom(paths) => apply_custom_paths(&paths, key, weight),
        FontSource::System(face) => try_load_system_face(&face, weight),
    };
    if !ok {
        let _ = FONT_MGR.try_with(|cell| {
            if let Ok(mut mgr) = cell.try_borrow_mut() {
                mgr.active_weight = weight;
            }
        });
        super::broadcast_appearance_change(true);
    }
}

/// 恢复默认字体、字号（自动）、字重及全部右键菜单比例微调项，立即刷新全应用 UI。
pub(crate) fn reset_default() {
    let _ = FONT_MGR.try_with(|cell| {
        if let Ok(mut mgr) = cell.try_borrow_mut() {
            mgr.custom_font_selected = false;
            mgr.custom_weight_selected = false;
            mgr.active_body_pt = None;
            mgr.menu_font_size_override = None;
            mgr.menu_item_ratio_override = None;
            mgr.menu_text_y_offset = 0.0;
            mgr.menu_embolden_override = None;
        }
    });
    init_default_base();
}

/// 退出清理：卸载私有字体并释放缓存的菜单字体（须在所有 UI 窗口销毁后调用）。
pub(crate) fn cleanup() {
    let _ = FONT_MGR.try_with(|cell| {
        if let Ok(mut mgr) = cell.try_borrow_mut() {
            *mgr = FontManager::default();
        }
    });
}

fn try_load_system_face(family: &str, weight: u16) -> bool {
    let installed = enum_installed_families();
    let Some(resolved) = resolve_gdi_face(&installed, family) else {
        return false;
    };
    let reg_fonts = registry::read_registry_fonts();
    let (menu_font, embolden) =
        match registry::match_registry_font_for_weight(&resolved, weight, &reg_fonts) {
            Some((path, from_hklm, exact)) => {
                let idx = sfnt::find_ttc_index_for_weight(&path, &resolved, weight);
                match open_menu_font(&path, idx, from_hklm) {
                    Some(font) => (Some(font), synthetic_embolden(weight, exact)),
                    None => (Font::load_system().ok(), synthetic_embolden(weight, false)),
                }
            }
            None => (Font::load_system().ok(), synthetic_embolden(weight, false)),
        };
    let key = format!("sys:{}", resolved.to_ascii_lowercase());
    let src = FontSource::System(resolved.clone());
    commit_font(key, src, resolved, weight, embolden, menu_font, None);
    true
}

pub(super) fn commit_font(
    key: String,
    source: FontSource,
    face: String,
    weight: u16,
    embolden: f32,
    menu_font: Option<Font>,
    next_guard: Option<PrivateFontGuard>,
) {
    let old = FONT_MGR
        .try_with(|cell| {
            let mut mgr = cell.try_borrow_mut().ok()?;
            mgr.active_key = key;
            mgr.active_source = source;
            mgr.active_face = face;
            mgr.active_weight = weight;
            mgr.menu_embolden = embolden;
            let old_font = mgr.menu_font.replace(menu_font);
            let old_guard = std::mem::replace(&mut mgr.private_guard, next_guard);
            Some((old_font, old_guard))
        })
        .ok()
        .flatten();
    // 先让所有窗口换上新 HFONT 并丢弃旧 UiFonts，再 RemoveFontResourceExW 与释放旧菜单字体。
    super::broadcast_appearance_change(true);
    drop(old);
}
