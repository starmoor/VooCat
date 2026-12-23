//! Windows 系统浅色/深色主题检测、注册表读取与 `WM_SETTINGCHANGE` 监听。
//! 子模块导航：子控件与窗口外观 `controls`、控件字体树 `fonts`。

use std::{
    mem::size_of,
    sync::atomic::{AtomicU8, Ordering},
};

use whisker_render::ui::Theme;
#[cfg(test)]
use whisker_render::ui::UiThemePreset;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::core::{PCWSTR, w};

mod controls;
mod fonts;
pub(crate) use controls::{
    apply_control_theme, apply_sidebar_acrylic, apply_tree_control_themes, apply_window_acrylic,
    apply_window_chrome, capture_blurred_backdrop, ctlcolor_btn, redraw_window_tree,
};
pub(crate) use fonts::apply_fonts_to_tree;

/// 自绘控件所在面板语义底色（绘制时按当前浅/深主题解析）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfaceRole {
    Window,
    Card,
}

impl SurfaceRole {
    pub(crate) const fn color(self, t: &Theme) -> [u8; 4] {
        match self {
            Self::Window => t.window_bg,
            Self::Card => t.card_bg,
        }
    }

    pub(crate) const fn brush(self, brushes: &super::UiBrushes) -> HBRUSH {
        match self {
            Self::Window => brushes.window_bg,
            Self::Card => brushes.card_bg,
        }
    }

    /// 按控件逻辑矩形是否完整落在任一分组卡片内，推导其真实父表面色角色。
    #[cfg(test)]
    pub(crate) fn for_rect(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        cards: &[whisker_render::ui::CardSpec],
    ) -> Self {
        let right = x + w;
        let bottom = y + h;
        let in_card = cards.iter().any(|c| {
            x >= c.rect.x && y >= c.rect.y && right <= c.rect.right() && bottom <= c.rect.bottom()
        });
        if in_card { Self::Card } else { Self::Window }
    }
}

const PERSONALIZE_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const APPS_USE_LIGHT_THEME: PCWSTR = w!("AppsUseLightTheme");

const STATE_UNINIT: u8 = 0;
const STATE_LIGHT: u8 = 1;
const STATE_DARK: u8 = 2;

static DARK_STATE: AtomicU8 = AtomicU8::new(STATE_UNINIT);
static STYLE_STATE: AtomicU8 = AtomicU8::new(0);
static MODE_STATE: AtomicU8 = AtomicU8::new(0);

const fn style_to_u8(style: whisker_render::ui::ThemeStyle) -> u8 {
    match style {
        whisker_render::ui::ThemeStyle::Modern => 0,
        whisker_render::ui::ThemeStyle::Cute => 1,
        whisker_render::ui::ThemeStyle::Midnight => 2,
    }
}

const fn style_from_u8(raw: u8) -> whisker_render::ui::ThemeStyle {
    match raw {
        1 => whisker_render::ui::ThemeStyle::Cute,
        2 => whisker_render::ui::ThemeStyle::Midnight,
        _ => whisker_render::ui::ThemeStyle::Modern,
    }
}

const fn mode_to_u8(mode: whisker_render::ui::ColorMode) -> u8 {
    match mode {
        whisker_render::ui::ColorMode::System => 0,
        whisker_render::ui::ColorMode::Light => 1,
        whisker_render::ui::ColorMode::Dark => 2,
    }
}

const fn mode_from_u8(raw: u8) -> whisker_render::ui::ColorMode {
    match raw {
        1 => whisker_render::ui::ColorMode::Light,
        2 => whisker_render::ui::ColorMode::Dark,
        _ => whisker_render::ui::ColorMode::System,
    }
}

/// 读取 `HKCU\...\Personalize\AppsUseLightTheme`；缺失或失败时默认浅色（返回 `false`）。
pub(crate) fn read_system_dark() -> bool {
    let mut hkey = HKEY::default();
    // SAFETY: 仅以只读权限查询当前用户主题注册表键，并在本函数返回前成对关闭句柄。
    let open = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PERSONALIZE_KEY,
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    };
    if open.is_err() {
        return false;
    }
    let mut ty = REG_VALUE_TYPE(0);
    let mut val = 1u32;
    let mut size = size_of::<u32>() as u32;
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            APPS_USE_LIGHT_THEME,
            None,
            Some(&mut ty),
            Some((&mut val as *mut u32).cast()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    res.is_ok() && ty == REG_DWORD && size == size_of::<u32>() as u32 && val == 0
}

/// 返回系统当前是否为深色模式；首次调用惰性读取系统注册表。
fn system_dark() -> bool {
    match DARK_STATE.load(Ordering::Relaxed) {
        STATE_LIGHT => false,
        STATE_DARK => true,
        _ => {
            let dark = read_system_dark();
            DARK_STATE.store(
                if dark { STATE_DARK } else { STATE_LIGHT },
                Ordering::Relaxed,
            );
            dark
        }
    }
}

/// 返回当前生效的正交主题规格（风格 × 明暗模式）。
pub fn spec() -> whisker_render::ui::UiThemeSpec {
    whisker_render::ui::UiThemeSpec::new(
        style_from_u8(STYLE_STATE.load(Ordering::Relaxed)),
        mode_from_u8(MODE_STATE.load(Ordering::Relaxed)),
    )
}

/// 切换全局正交主题规格；若风格或明暗发生变化则广播热更新所有已打开窗口并返回 `true`。
pub fn set_spec(next: whisker_render::ui::UiThemeSpec) -> bool {
    let sc = style_to_u8(next.style);
    let mc = mode_to_u8(next.mode);
    let prev_s = STYLE_STATE.swap(sc, Ordering::Relaxed);
    let prev_m = MODE_STATE.swap(mc, Ordering::Relaxed);
    if prev_s != sc || prev_m != mc {
        super::broadcast_appearance_change(false);
        true
    } else {
        false
    }
}

/// 返回当前选中的全局 UI 主题预设（兼容旧接口）。
#[cfg(test)]
pub fn preset() -> UiThemePreset {
    let s = spec();
    match (s.style, s.mode) {
        (whisker_render::ui::ThemeStyle::Modern, whisker_render::ui::ColorMode::Light) => {
            UiThemePreset::Light
        }
        (whisker_render::ui::ThemeStyle::Modern, whisker_render::ui::ColorMode::Dark) => {
            UiThemePreset::Dark
        }
        (whisker_render::ui::ThemeStyle::Cute, _) => UiThemePreset::WarmPaper,
        (whisker_render::ui::ThemeStyle::Midnight, _) => UiThemePreset::Midnight,
        _ => UiThemePreset::System,
    }
}

/// 切换全局 UI 主题预设（兼容旧接口，自动映射到正交规格）。
#[cfg(test)]
pub fn set_preset(next: UiThemePreset) -> bool {
    set_spec(whisker_render::ui::UiThemeSpec::from_preset(next))
}

/// 返回当前生效的主题是否为深色（按当前主题规格与系统状态解析）。
pub(crate) fn is_dark() -> bool {
    current().is_dark()
}

/// 返回当前生效的视觉主题令牌（按风格、明暗模式与系统深浅状态解析）。
pub(crate) fn current() -> &'static Theme {
    Theme::resolve_spec(spec(), system_dark())
}

/// 判断 `WM_SETTINGCHANGE` 的 `lparam` 是否为 `"ImmersiveColorSet"`（有界读取，避免越界）。
pub(crate) fn is_immersive_color_change(lparam: LPARAM) -> bool {
    if lparam.0 == 0 {
        return false;
    }
    const TARGET: &str = "ImmersiveColorSet";
    const MAX_UNITS: usize = 64;
    let ptr = lparam.0 as *const u16;
    let mut len = 0usize;
    while len < MAX_UNITS {
        // SAFETY: `WM_SETTINGCHANGE` 非空 `lparam` 指向 NUL 结尾 UTF-16 串，且受 `MAX_UNITS` 限制。
        let unit = unsafe { *ptr.add(len) };
        if unit == 0 {
            break;
        }
        len += 1;
    }
    if len != TARGET.len() {
        return false;
    }
    // SAFETY: 前 `len` 个 `u16` 均已在上方循环读取确认位于终止符之前。
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    slice
        .iter()
        .zip(TARGET.bytes())
        .all(|(&u, b)| u <= 0x7F && (u as u8).eq_ignore_ascii_case(&b))
}

/// 重新读取系统注册表并刷新缓存；当前处于「跟随系统」明暗模式且系统深浅变化时，广播热更新全部已打开窗口。
pub(crate) fn sync_system_theme() -> bool {
    let prev = system_dark();
    let next = read_system_dark();
    DARK_STATE.store(
        if next { STATE_DARK } else { STATE_LIGHT },
        Ordering::Relaxed,
    );
    if spec().mode == whisker_render::ui::ColorMode::System && prev != next {
        super::broadcast_appearance_change(false);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests;
