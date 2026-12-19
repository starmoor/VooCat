//! Windows 默认 UI 字体加载：启动时优先尝试启用 `PingFang.ttc` 原生 `500 Medium` 字面，缺失或失败时静默回退 `Microsoft YaHei UI (400)`。
//! 仅作用于原生 Win32 控件与自绘弹出菜单，不安装到系统，也不改动猫头顶气泡的 `app.font`。
//! 子模块导航：自定义字体扫描与私有加载 `custom`、注册表扫描与族名匹配 `registry`。

use std::cell::RefCell;

use whisker_render::text::Font;
use windows::Win32::Graphics::Gdi::{FR_PRIVATE, RemoveFontResourceExW};
use windows::core::PCWSTR;

use super::sfnt;

mod custom;
mod registry;

use custom::{open_menu_font, try_load_custom_pingfang};
use registry::{
    PINGFANG_DEFAULT_WEIGHT, enum_installed_families, resolve_gdi_face, synthetic_embolden,
};

/// 默认 Windows UI 字体族名（缺失或失败时的强制回退目标）。
pub(crate) const DEFAULT_FACE: &str = "Microsoft YaHei UI";
/// 默认回退字重（常规 400）。
pub(crate) const DEFAULT_WEIGHT: u16 = 400;

const PINGFANG_SYSTEM_FAMILY: &str = "PingFang SC";

pub(super) struct PrivateFontGuard {
    wide_path: Vec<u16>,
}

impl Drop for PrivateFontGuard {
    fn drop(&mut self) {
        // SAFETY: 仅卸载本结构体曾通过 `AddFontResourceExW(..., FR_PRIVATE, None)` 成功注册的路径。
        unsafe {
            let _ = RemoveFontResourceExW(PCWSTR(self.wide_path.as_ptr()), FR_PRIVATE.0, None);
        }
    }
}

struct FontManager {
    active_face: String,
    active_weight: u16,
    /// 自绘菜单单文件字体缺少对应字重时的克制合成加粗强度（`0.0..=1.0`）。
    menu_embolden: f32,
    /// 自绘菜单使用的字体缓存；`None` 表示尚未惰性加载。
    menu_font: Option<Option<Font>>,
    private_guard: Option<PrivateFontGuard>,
}

impl Default for FontManager {
    fn default() -> Self {
        Self {
            active_face: DEFAULT_FACE.to_string(),
            active_weight: DEFAULT_WEIGHT,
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

/// 返回当前生效的 UI 字重（苹方命中时为 500，否则为 400）。
pub(crate) fn active_weight() -> u16 {
    read_mgr(|m| m.active_weight).unwrap_or(DEFAULT_WEIGHT)
}

/// 返回自绘弹出菜单当前应使用的克制合成加粗强度（`0.0` 表示已匹配真实字重文件或常规字重）。
pub(crate) fn menu_embolden() -> f32 {
    read_mgr(|m| m.menu_embolden).unwrap_or(0.0)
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

/// 启动时自动尝试启用苹方原生 500 字重；缺失或失败时静默保持 `Microsoft YaHei UI (400)`。
pub(crate) fn init_default() {
    if !try_load_custom_pingfang() {
        try_load_system_pingfang();
    }
}

/// 退出清理：卸载私有字体并释放缓存的菜单字体（须在所有 UI 窗口销毁后调用）。
pub(crate) fn cleanup() {
    let _ = FONT_MGR.try_with(|cell| {
        if let Ok(mut mgr) = cell.try_borrow_mut() {
            *mgr = FontManager::default();
        }
    });
}

fn try_load_system_pingfang() {
    let installed = enum_installed_families();
    let Some(resolved) = resolve_gdi_face(&installed, PINGFANG_SYSTEM_FAMILY) else {
        return;
    };
    let weight = PINGFANG_DEFAULT_WEIGHT;
    let reg_fonts = registry::read_registry_fonts();
    let (menu_font, embolden) = match registry::match_registry_font_for_weight(
        PINGFANG_SYSTEM_FAMILY,
        weight,
        &reg_fonts,
    ) {
        Some((path, from_hklm, exact)) => {
            let idx = sfnt::find_ttc_index_for_weight(&path, PINGFANG_SYSTEM_FAMILY, weight);
            match open_menu_font(&path, idx, from_hklm) {
                Some(font) => (Some(font), synthetic_embolden(weight, exact)),
                None => (Font::load_system().ok(), synthetic_embolden(weight, false)),
            }
        }
        None => (Font::load_system().ok(), synthetic_embolden(weight, false)),
    };
    commit_font(resolved, weight, embolden, menu_font, None);
}

pub(super) fn commit_font(
    face: String,
    weight: u16,
    embolden: f32,
    menu_font: Option<Font>,
    next_guard: Option<PrivateFontGuard>,
) {
    let old = FONT_MGR
        .try_with(|cell| {
            let mut mgr = cell.try_borrow_mut().ok()?;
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
