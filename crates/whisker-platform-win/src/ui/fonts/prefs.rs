//! 界面字体与右键菜单比例微调配置的轻量持久化（`<数据根>/config/ui_font.conf`）。

use std::{fs, path::PathBuf};

/// 可持久化的界面字体与右键菜单微调偏好快照。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FontPrefs {
    /// 用户显式选中的字体键名（`None` 表示跟随启动自动检测：苹方 500 → 微软雅黑 500）。
    pub(crate) font_key: Option<String>,
    /// 用户显式指定的字重（`None` 表示跟随默认 500）。
    pub(crate) weight: Option<u16>,
    /// 手动正文字号（`None` 为自动）。
    pub(crate) body_pt: Option<i32>,
    /// 手动右键菜单字号（`None` 为自动）。
    pub(crate) menu_font_size: Option<f32>,
    /// 手动右键菜单行高比例（`None` 为自动）。
    pub(crate) menu_item_ratio: Option<f32>,
    /// 右键菜单文字垂直偏移（默认 `0.0`）。
    pub(crate) menu_text_y_offset: f32,
    /// 手动右键菜单微粗覆写（`None` 为自动）。
    pub(crate) menu_embolden: Option<f32>,
}

impl Default for FontPrefs {
    fn default() -> Self {
        Self {
            font_key: None,
            weight: None,
            body_pt: None,
            menu_font_size: None,
            menu_item_ratio: None,
            menu_text_y_offset: 0.0,
            menu_embolden: None,
        }
    }
}

impl FontPrefs {
    /// 是否全部处于默认/自动状态（用于清理配置文件）。
    pub(crate) fn is_default(&self) -> bool {
        self.font_key.is_none()
            && self.weight.is_none()
            && self.body_pt.is_none()
            && self.menu_font_size.is_none()
            && self.menu_item_ratio.is_none()
            && self.menu_text_y_offset.abs() < 1e-4
            && self.menu_embolden.is_none()
    }
}

fn prefs_path() -> Option<PathBuf> {
    whisker_core::paths::AppDirs::detect()
        .ok()
        .map(|d| d.config_dir().join("ui_font.conf"))
}

/// 从 `<数据根>/config/ui_font.conf` 读取已保存的字体偏好；不存在或不可读时返回 `None`。
pub(super) fn load_prefs() -> Option<FontPrefs> {
    let path = prefs_path()?;
    let text = fs::read_to_string(path).ok()?;
    Some(parse_prefs(&text))
}

/// 将字体偏好持久化到 `<数据根>/config/ui_font.conf`；全为默认时删除旧文件。
pub(super) fn save_prefs_file(prefs: &FontPrefs) {
    let Some(path) = prefs_path() else {
        return;
    };
    if prefs.is_default() {
        let _ = fs::remove_file(path);
        return;
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let body = serialize_prefs(prefs);
    let tmp = path.with_extension("conf.tmp");
    if fs::write(&tmp, body.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &path).or_else(|_| {
            let _ = fs::remove_file(&path);
            fs::rename(&tmp, &path)
        });
    }
}

fn serialize_prefs(p: &FontPrefs) -> String {
    let mut lines = Vec::new();
    if let Some(key) = &p.font_key {
        lines.push(format!("font_key={key}"));
    }
    if let Some(w) = p.weight {
        lines.push(format!("weight={w}"));
    }
    if let Some(pt) = p.body_pt {
        lines.push(format!("body_pt={pt}"));
    }
    if let Some(sz) = p.menu_font_size {
        lines.push(format!("menu_font_size={sz:.2}"));
    }
    if let Some(r) = p.menu_item_ratio {
        lines.push(format!("menu_item_ratio={r:.3}"));
    }
    if p.menu_text_y_offset.abs() >= 1e-4 {
        lines.push(format!("menu_text_y_offset={:.2}", p.menu_text_y_offset));
    }
    if let Some(emb) = p.menu_embolden {
        lines.push(format!("menu_embolden={emb:.3}"));
    }
    lines.push(String::new());
    lines.join("\n")
}

fn parse_prefs(text: &str) -> FontPrefs {
    let mut p = FontPrefs::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let v = v.trim();
        match k {
            "font_key" if !v.is_empty() => p.font_key = Some(v.to_string()),
            "weight" => {
                if let Ok(w) = v.parse::<u16>() {
                    p.weight = Some(w.clamp(300, 700));
                }
            }
            "body_pt" => {
                if let Ok(pt) = v.parse::<i32>() {
                    p.body_pt = Some(pt.clamp(12, 18));
                }
            }
            "menu_font_size" => {
                if let Ok(sz) = v.parse::<f32>()
                    && sz.is_finite()
                {
                    p.menu_font_size = Some(sz.clamp(13.0, 22.0));
                }
            }
            "menu_item_ratio" => {
                if let Ok(r) = v.parse::<f32>()
                    && r.is_finite()
                {
                    p.menu_item_ratio = Some(r.clamp(1.22, 1.80));
                }
            }
            "menu_text_y_offset" => {
                if let Ok(off) = v.parse::<f32>()
                    && off.is_finite()
                {
                    p.menu_text_y_offset = off.clamp(-2.0, 2.0);
                }
            }
            "menu_embolden" => {
                if let Ok(emb) = v.parse::<f32>()
                    && emb.is_finite()
                {
                    p.menu_embolden = Some(emb.clamp(0.0, 1.0));
                }
            }
            _ => {}
        }
    }
    p
}
