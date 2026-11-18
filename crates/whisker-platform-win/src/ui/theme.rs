//! Windows 系统浅色/深色主题检测、注册表读取、`WM_SETTINGCHANGE` 监听与 `DarkMode_Explorer` 控件主题切换。

use std::{
    ffi::c_void,
    mem::size_of,
    sync::atomic::{AtomicU8, Ordering},
};

use whisker_core::geom::Rect;
use whisker_render::{
    frame::Frame,
    ui::{Theme, colorref, menu::blur_backdrop},
};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, HBRUSH, HFONT, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
    RedrawWindow,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::Win32::UI::Controls::{COMBOBOXINFO, GetComboBoxInfo, SetWindowTheme};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GWL_STYLE, GetClassNameW, GetClientRect, GetWindowLongPtrW, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetWindowPos, WM_GETFONT,
    WM_SETFONT, WS_VSCROLL,
};
use windows::core::{BOOL, PCWSTR, w};

use super::segmented;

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
const DARK_EXPLORER: PCWSTR = w!("DarkMode_Explorer");

const STATE_UNINIT: u8 = 0;
const STATE_LIGHT: u8 = 1;
const STATE_DARK: u8 = 2;

static DARK_STATE: AtomicU8 = AtomicU8::new(STATE_UNINIT);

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

/// 返回当前生效的主题是否为深色；首次调用惰性读取系统注册表。
pub(crate) fn is_dark() -> bool {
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

/// 返回当前生效的 Sequoia 视觉主题令牌（浅色或深色）。
pub(crate) fn current() -> &'static Theme {
    Theme::sequoia(is_dark())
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

/// 重新读取系统注册表并刷新缓存；若深浅模式发生变化则广播热更新所有已打开窗口。
pub(crate) fn sync_system_theme() -> bool {
    let prev = is_dark();
    let next = read_system_dark();
    DARK_STATE.store(
        if next { STATE_DARK } else { STATE_LIGHT },
        Ordering::Relaxed,
    );
    if prev != next {
        super::broadcast_appearance_change(false);
        true
    } else {
        false
    }
}

/// 为顶层窗口应用 DWM 深浅沉浸标题栏、圆角与融合配色；不支持的属性静默忽略。
pub(crate) fn apply_window_chrome(hwnd: HWND) {
    if hwnd.is_invalid() {
        return;
    }
    let dark = is_dark();
    let theme = Theme::sequoia(dark);
    let set = |attr, val: u32| unsafe {
        let _ = DwmSetWindowAttribute(hwnd, attr, (&val as *const u32).cast::<c_void>(), 4);
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
    set(DWMWA_CAPTION_COLOR, colorref(theme.window_bg));
    set(DWMWA_TEXT_COLOR, colorref(theme.text_primary));
    set(DWMWA_BORDER_COLOR, colorref(theme.card_border_solid));
}

/// 为带滚动条或列表框的 Win32 控件应用 `DarkMode_Explorer`（浅色时恢复默认主题）。
pub(crate) unsafe fn apply_control_theme(hwnd: HWND) {
    if hwnd.is_invalid() {
        return;
    }
    let dark = is_dark();
    // SAFETY: 句柄为当前 UI 线程的本进程控件，`PCWSTR` 为静态常量或空指针。
    unsafe {
        if dark {
            let _ = SetWindowTheme(hwnd, DARK_EXPLORER, None);
        } else {
            let _ = SetWindowTheme(hwnd, PCWSTR::null(), PCWSTR::null());
        }
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// 遍历子控件树，对列表框、组合框、滚动视口及带垂直滚动条的编辑框同步 `DarkMode_Explorer`。
pub(crate) unsafe fn apply_tree_control_themes(root: HWND) {
    if root.is_invalid() {
        return;
    }
    // SAFETY: 回调捕获异常不跨 FFI 展开，仅对本进程子控件更新主题。
    unsafe {
        let _ = EnumChildWindows(Some(root), Some(enum_theme_cb), LPARAM(0));
    }
}

unsafe extern "system" fn enum_theme_cb(hwnd: HWND, _lparam: LPARAM) -> BOOL {
    let _ = std::panic::catch_unwind(|| unsafe {
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf).max(0) as usize;
        if len == 0 {
            return;
        }
        let class = String::from_utf16_lossy(&buf[..len.min(buf.len())]);
        let is_combo = class.eq_ignore_ascii_case("ComboBox");
        let needs_theme = if is_combo
            || class.eq_ignore_ascii_case("ListBox")
            || class.eq_ignore_ascii_case("ScrollBar")
            || class == "VooCatDebugScrollPane"
        {
            true
        } else if class.eq_ignore_ascii_case("Edit") {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            (style & WS_VSCROLL.0) != 0
        } else {
            false
        };
        if needs_theme {
            apply_control_theme(hwnd);
        }
        if is_combo {
            let mut cbi = COMBOBOXINFO {
                cbSize: size_of::<COMBOBOXINFO>() as u32,
                ..Default::default()
            };
            if GetComboBoxInfo(hwnd, &mut cbi).is_ok() && !cbi.hwndList.is_invalid() {
                apply_control_theme(cbi.hwndList);
            }
        }
    });
    BOOL(1)
}

/// 在浮窗 `ShowWindow` 之前截取其客户区背后的桌面画面并做高斯模糊，供磨砂背板复用。
pub(crate) fn capture_blurred_backdrop(hwnd: HWND, dpi: i32) -> Option<Frame> {
    if hwnd.is_invalid() {
        return None;
    }
    let mut rc = RECT::default();
    let mut pt = POINT::default();
    // SAFETY: 仅查询同线程窗口客户区矩形与屏幕原点。
    unsafe {
        GetClientRect(hwnd, &mut rc).ok()?;
        if !ClientToScreen(hwnd, &mut pt).as_bool() {
            return None;
        }
    }
    let pw = rc.right.saturating_sub(rc.left);
    let ph = rc.bottom.saturating_sub(rc.top);
    if pw <= 0 || ph <= 0 {
        return None;
    }
    let raw = crate::capture::capture_region(Rect::new(pt.x, pt.y, pw, ph)).ok()?;
    Some(blur_backdrop(&raw, super::dpi_scale(dpi)))
}

/// 刷新顶层窗口标题栏 chrome、非客户区边框与全部子控件重绘。
pub(crate) unsafe fn redraw_window_tree(hwnd: HWND) {
    if hwnd.is_invalid() {
        return;
    }
    apply_window_chrome(hwnd);
    unsafe {
        let _ = RedrawWindow(
            Some(hwnd),
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
        );
    }
}

struct FontSwap {
    old: [HFONT; 4],
    new: [HFONT; 4],
    dpi: i32,
}

/// 将子控件树中引用 `old` 槽位的 `HFONT` 替换为对应 `new` 槽位（调用方须在之后再释放旧 `UiFonts`）。
pub(crate) unsafe fn apply_fonts_to_tree(root: HWND, old: [HFONT; 4], new: [HFONT; 4], dpi: i32) {
    if root.is_invalid() {
        return;
    }
    let swap = FontSwap { old, new, dpi };
    let ptr = (&swap as *const FontSwap) as isize;
    // SAFETY: 回调捕获 panic，且 `swap` 在同步枚举期间保持有效。
    unsafe {
        let _ = EnumChildWindows(Some(root), Some(apply_font_cb), LPARAM(ptr));
    }
}

unsafe extern "system" fn apply_font_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if lparam.0 == 0 {
        return BOOL(1);
    }
    let _ = std::panic::catch_unwind(|| unsafe {
        let swap = &*(lparam.0 as *const FontSwap);
        let mut buf = [0u16; 48];
        let len = GetClassNameW(hwnd, &mut buf).max(0) as usize;
        if len == segmented::CLASS_NAME_STR.len()
            && buf[..len]
                .iter()
                .zip(segmented::CLASS_NAME_STR.bytes())
                .all(|(&u, b)| u == u16::from(b))
        {
            segmented::update_style(hwnd, (swap.new[0], swap.new[1]), swap.dpi);
            return;
        }
        let cur = SendMessageW(hwnd, WM_GETFONT, None, None).0 as isize;
        if cur != 0
            && let Some(idx) = swap
                .old
                .iter()
                .position(|f| !f.is_invalid() && f.0 as isize == cur)
        {
            let next = swap.new[idx];
            if !next.is_invalid() {
                SendMessageW(
                    hwnd,
                    WM_SETFONT,
                    Some(WPARAM(next.0 as usize)),
                    Some(LPARAM(0)),
                );
            }
        }
    });
    BOOL(1)
}

/// 统一处理 `WM_CTLCOLORBTN`：按自绘控件绑定的父表面角色返回精确底色画刷，避免系统默认灰底闪烁外直角。
pub(crate) unsafe fn ctlcolor_btn(
    ctrl: HWND,
    brushes: &super::UiBrushes,
    fallback: SurfaceRole,
) -> windows::Win32::Foundation::LRESULT {
    let role = unsafe { super::widgets::surface_role(ctrl) }.unwrap_or(fallback);
    windows::Win32::Foundation::LRESULT(role.brush(brushes).0 as isize)
}

#[cfg(test)]
mod tests {
    use super::SurfaceRole;
    use whisker_render::ui::{
        CardSpec, SEQUOIA, SEQUOIA_DARK,
        controls::{
            ButtonKind, ControlState, SegmentedState, ToggleAlign, render_button_frame,
            render_checkbox_frame, render_segmented_frame, render_toggle_frame,
        },
    };

    #[test]
    fn surface_role_resolves_card_vs_window_and_matches_control_corners() {
        let cards = [CardSpec::new(16.0, 30.0, 516.0, 134.0)];
        assert_eq!(
            SurfaceRole::for_rect(30.0, 40.0, 136.0, 26.0, &cards),
            SurfaceRole::Card
        );
        assert_eq!(
            SurfaceRole::for_rect(452.0, 750.0, 80.0, 28.0, &cards),
            SurfaceRole::Window
        );
        for t in [&SEQUOIA, &SEQUOIA_DARK] {
            for role in [SurfaceRole::Card, SurfaceRole::Window] {
                let bg = role.color(t);
                for (pw, ph, scale) in [(84u32, 28u32, 1.0f32), (126, 42, 1.5)] {
                    for kind in [
                        ButtonKind::Primary,
                        ButtonKind::Secondary,
                        ButtonKind::Destructive,
                    ] {
                        let f = render_button_frame(
                            pw,
                            ph,
                            scale,
                            bg,
                            t,
                            kind,
                            ControlState::default(),
                        )
                        .expect("button frame");
                        assert_eq!(&f.rgba[0..4], &bg);
                        assert_eq!(&f.rgba[((pw - 1) as usize * 4)..][..4], &bg);
                        assert_eq!(&f.rgba[((ph - 1) as usize * pw as usize * 4)..][..4], &bg);
                    }
                    let tog = render_toggle_frame(
                        pw,
                        ph,
                        scale,
                        bg,
                        t,
                        ToggleAlign::Right,
                        ControlState::default(),
                    )
                    .expect("toggle frame");
                    assert_eq!(&tog.rgba[0..4], &bg);
                    let chk = render_checkbox_frame(pw, ph, scale, bg, t, ControlState::default())
                        .expect("checkbox frame");
                    assert_eq!(&chk.rgba[0..4], &bg);
                    let seg = render_segmented_frame(
                        pw * 2,
                        ph,
                        scale,
                        bg,
                        t,
                        SegmentedState {
                            count: 3,
                            selected: 0,
                            hovered: None,
                            pressed: None,
                            focused: false,
                            disabled: false,
                        },
                    )
                    .expect("segmented frame");
                    assert_eq!(&seg.rgba[0..4], &bg);
                    assert_eq!(&seg.rgba[((pw * 2 - 1) as usize * 4)..][..4], &bg);
                }
            }
        }
    }
}
