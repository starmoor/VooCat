//! 设置面板实例改名逻辑：猫名校验、按实例写回 `persona.toml` 与列表行刷新。

use std::path::Path;

use windows::core::PCWSTR;

use crate::settings_dialog::handlers::read_text;
use crate::settings_dialog::*;

fn write_instance_persona_name(data_dir: &str, id: &str, name: &str) -> std::io::Result<()> {
    if !whisker_core::paths::is_safe_id(id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "非法实例 ID",
        ));
    }
    let cfg_dir = Path::new(data_dir)
        .join("instances")
        .join(id)
        .join("config");
    std::fs::create_dir_all(&cfg_dir)?;
    let path = cfg_dir.join("persona.toml");
    let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
    let name_line = format!("name = \"{escaped}\"");
    let (mut out, mut replaced) = (Vec::new(), false);
    if let Ok(existing) = std::fs::read_to_string(&path) {
        for line in existing.lines() {
            let t = line.trim_start();
            if !replaced && t.starts_with("name") && t[4..].trim_start().starts_with('=') {
                out.push(name_line.clone());
                replaced = true;
            } else {
                out.push(line.to_string());
            }
        }
    }
    if !replaced {
        out.insert(0, name_line);
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, format!("{}\n", out.join("\n")).as_bytes())?;
    std::fs::rename(&tmp, &path)
}

fn validate_cat_name(raw: &str) -> Result<String, &'static str> {
    let clean = raw.trim();
    if clean.is_empty() {
        return Err("猫名不能为空");
    }
    if clean.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{206F}'
                    | '\u{FEFF}'
            )
    }) {
        return Err("猫名里不能包含控制或隐形字符");
    }
    if clean.chars().count() > 8 {
        return Err("猫名最多 8 个字");
    }
    Ok(clean.to_string())
}

pub(in crate::settings_dialog) unsafe fn handle_rename_instance(hwnd: HWND) {
    let Some(list) = (unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_INST_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let raw = unsafe { read_text(hwnd, ID_CAT_NAME) };
    let name = match validate_cat_name(&raw) {
        Ok(n) => n,
        Err(msg) => {
            let (m, t) = (to_wide(msg), to_wide("改名失败"));
            unsafe {
                MessageBoxW(
                    Some(hwnd),
                    PCWSTR(m.as_ptr()),
                    PCWSTR(t.as_ptr()),
                    MB_OK | MB_ICONWARNING,
                );
            }
            return;
        }
    };
    let Some((item, data_dir)) = with_active(|s| {
        s.instances
            .get(idx)
            .cloned()
            .map(|it| (it, s.current_data_dir.clone()))
    })
    .flatten() else {
        return;
    };
    if let Err(e) = write_instance_persona_name(&data_dir, &item.id, &name) {
        let (m, t) = (to_wide(&format!("保存猫名失败：{e}")), to_wide("改名失败"));
        unsafe {
            MessageBoxW(
                Some(hwnd),
                PCWSTR(m.as_ptr()),
                PCWSTR(t.as_ptr()),
                MB_OK | MB_ICONWARNING,
            );
        }
        return;
    }
    whisker_platform::settings::set_instance_cat_name(item.id.clone(), name.clone());
    let _ = with_active(|s| {
        s.instance_names.insert(item.id.clone(), name.clone());
    });
    let row = whisker_platform::settings::format_instance_row(
        &item.id,
        Some(&name),
        item.running,
        item.is_self,
    );
    let w = to_wide(&row);
    unsafe {
        SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
        SendMessageW(
            list,
            LB_INSERTSTRING_MSG,
            Some(WPARAM(idx)),
            Some(LPARAM(w.as_ptr() as isize)),
        );
        SendMessageW(list, LB_SETCURSEL_MSG, Some(WPARAM(idx)), None);
    }
}
