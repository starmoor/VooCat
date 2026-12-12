//! GDI 已安装字体族名枚举、族名匹配与新增注册字面择优逻辑。

use std::collections::HashMap;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Gdi::{
    DEFAULT_CHARSET, EnumFontFamiliesExW, GetDC, LOGFONTW, ReleaseDC, TEXTMETRICW,
};

/// 枚举当前 GDI 可见字体族名，键为 ASCII 小写名，值为原始族名。
pub(in crate::ui::fonts) fn enum_installed_families() -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    // SAFETY: `GetDC(None)` 返回屏幕 DC，回调仅同步写入栈上 `out`，随后成对 `ReleaseDC`。
    unsafe {
        let hdc = GetDC(Some(HWND::default()));
        if !hdc.is_invalid() {
            let lf = LOGFONTW {
                lfCharSet: DEFAULT_CHARSET,
                ..Default::default()
            };
            let ptr = (&mut out as *mut HashMap<String, String>) as isize;
            let _ = EnumFontFamiliesExW(hdc, &lf, Some(enum_font_cb), LPARAM(ptr), 0);
            let _ = ReleaseDC(Some(HWND::default()), hdc);
        }
    }
    out
}

pub(in crate::ui::fonts) fn resolve_gdi_face(
    installed: &HashMap<String, String>,
    face: &str,
) -> Option<String> {
    let key = face.to_ascii_lowercase();
    if let Some(exact) = installed.get(&key) {
        return Some(exact.clone());
    }
    let trimmed = key.trim_start_matches('.');
    if trimmed != key
        && let Some(exact) = installed.get(trimmed)
    {
        return Some(exact.clone());
    }
    installed
        .iter()
        .find(|(k, _)| k.starts_with(&key) || k.trim_start_matches('.') == trimmed)
        .map(|(_, v)| v.clone())
}

unsafe extern "system" fn enum_font_cb(
    lpelfe: *const LOGFONTW,
    _lpntme: *const TEXTMETRICW,
    _font_type: u32,
    lparam: LPARAM,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if lpelfe.is_null() || lparam.0 == 0 {
            return 1;
        }
        // SAFETY: `EnumFontFamiliesExW` 保证 `lpelfe` 有效，且 `lparam` 指向同步调用栈上的 `HashMap`。
        let lf = unsafe { &*lpelfe };
        // SAFETY: 回调期间独占访问调用栈上的 `HashMap`。
        let out = unsafe { &mut *(lparam.0 as *mut HashMap<String, String>) };
        let len = lf
            .lfFaceName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(lf.lfFaceName.len());
        let name = String::from_utf16_lossy(&lf.lfFaceName[..len]);
        if !name.is_empty() && !name.starts_with('@') {
            out.entry(name.to_ascii_lowercase()).or_insert(name);
        }
        1
    }))
    .unwrap_or(0)
}

/// 从 `AddFontResourceExW` 新增的 GDI 族名里挑出最适合的简体/主族名（用于中文系统本地化名称兜底）。
pub(in crate::ui::fonts) fn pick_newly_registered_face(
    before: &HashMap<String, String>,
    after: &HashMap<String, String>,
) -> Option<String> {
    after
        .iter()
        .filter(|(k, _)| !before.contains_key(*k))
        .max_by_key(|(low, raw)| {
            let mut score = 0i32;
            if raw.starts_with('.') {
                score -= 200;
            }
            if low.contains(" sc") || raw.ends_with("-简") || raw.contains("简体") {
                score += 100;
            }
            if raw.ends_with("-繁") || low.contains(" tc") || low.contains(" hk") {
                score -= 60;
            }
            (score, std::cmp::Reverse(raw.len()))
        })
        .map(|(_, raw)| raw.clone())
}
