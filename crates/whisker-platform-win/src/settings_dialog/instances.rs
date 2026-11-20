//! 设置面板 Card 4「实例管理」交互逻辑：选中回填猫名、按实例改名、停止实例与安全删除。

use std::path::Path;

use windows::core::PCWSTR;

use whisker_render::ui::controls::ButtonKind;

use crate::ui::SurfaceRole;

use super::controls::{Builder, R_CAT_NAME, R_INST_LIST, br};
use super::handlers::read_text;
use super::*;

/// 构建 Card 4「实例管理」列表、按钮与猫名输入控件。
pub(super) unsafe fn populate_instances_card(b: &Builder, view: &SettingsView) {
    // SAFETY: 调用方已创建父对话框并在 UI 线程填充子控件。
    unsafe {
        b.label(ID_SEC_INST, "实例管理", br(22, 566, 120, 18), true);
        let inst_list = b.listbox(ID_INST_LIST, R_INST_LIST);
        let default_idx = view.instances.iter().position(|it| it.is_self).unwrap_or(0);
        let mut default_name = String::new();
        for (i, item) in view.instances.iter().enumerate() {
            let cat = whisker_platform::settings::instance_cat_name(&item.id);
            if i == default_idx {
                default_name = cat.clone().unwrap_or_default();
            }
            let line = whisker_platform::settings::format_instance_row(
                &item.id,
                cat.as_deref(),
                item.running,
                item.is_self,
            );
            let w = to_wide(&line);
            SendMessageW(
                inst_list,
                LB_ADDSTRING_MSG,
                None,
                Some(LPARAM(w.as_ptr() as isize)),
            );
        }
        if !view.instances.is_empty() {
            SendMessageW(inst_list, LB_SETCURSEL_MSG, Some(WPARAM(default_idx)), None);
        }
        for (id, label, y, kind) in [
            (ID_INST_NEW, "新开一只猫", 596, ButtonKind::Secondary),
            (ID_INST_STOP, "停止选中", 627, ButtonKind::Secondary),
            (ID_INST_DEL, "删除实例", 658, ButtonKind::Destructive),
        ] {
            let _ = b.button(id, label, br(434, y, 84, 26), kind, SurfaceRole::Card);
        }
        b.label(ID_LBL_CAT_NAME, "猫名", br(30, 697, 40, 18), false);
        b.edit(
            ID_CAT_NAME,
            &default_name,
            R_CAT_NAME,
            ES_AUTOHSCROLL as u32,
            "选中实例后输入新猫名（最多 8 字）",
        );
        let _ = b.button(
            ID_INST_RENAME,
            "改名",
            br(434, 692, 84, 28),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
    }
}

pub(super) unsafe fn handle_stop_instance(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_INST_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let removed = with_active(|state| {
        if idx < state.instances.len() {
            let item = state.instances.remove(idx);
            if !state.stop_instance_ids.contains(&item.id) {
                state.stop_instance_ids.push(item.id);
            }
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    if removed {
        unsafe {
            SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(idx)), None);
            sync_selected_instance_name(hwnd);
        }
    }
}

pub(super) unsafe fn sync_selected_instance_name(hwnd: HWND) {
    let (Ok(list), Ok(edit)) = (unsafe { GetDlgItem(Some(hwnd), ID_INST_LIST) }, unsafe {
        GetDlgItem(Some(hwnd), ID_CAT_NAME)
    }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    let name = (sel >= 0)
        .then(|| {
            with_active(|s| {
                s.instances
                    .get(sel as usize)
                    .and_then(|it| s.instance_names.get(&it.id))
                    .cloned()
            })
            .flatten()
        })
        .flatten()
        .unwrap_or_default();
    let w = to_wide(&name);
    unsafe {
        let _ = SetWindowTextW(edit, PCWSTR(w.as_ptr()));
    }
}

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

pub(super) unsafe fn handle_rename_instance(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_INST_LIST) }) else {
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

pub(super) unsafe fn handle_delete_instance(hwnd: HWND) {
    let Ok(list) = (unsafe { GetDlgItem(Some(hwnd), ID_INST_LIST) }) else {
        return;
    };
    let sel = unsafe { SendMessageW(list, LB_GETCURSEL_MSG, None, None).0 };
    if sel < 0 {
        return;
    }
    let idx = sel as usize;
    let Some((item, data_dir)) = with_active(|s| {
        s.instances
            .get(idx)
            .cloned()
            .map(|it| (it, s.current_data_dir.clone()))
    })
    .flatten() else {
        return;
    };
    if !whisker_core::paths::is_safe_id(&item.id) {
        return;
    }
    let prompt = if item.is_self {
        format!(
            "确定删除当前正在运行的实例「{}」吗？\n\n将永久删除该实例的档案与日志，并退出当前实例。\n若这是最后一个实例，下次启动将自动进入开箱。",
            item.id
        )
    } else {
        format!(
            "确定删除实例「{}」吗？\n\n将永久删除该实例的档案与日志，此操作不可恢复。",
            item.id
        )
    };
    let (msg_w, title_w) = (to_wide(&prompt), to_wide("确认删除实例"));
    // SAFETY: 确认弹窗前已释放 ACTIVE 借用，防止模态消息循环重入借用冲突。
    let choice = unsafe {
        MessageBoxW(
            Some(hwnd),
            PCWSTR(msg_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    };
    if choice != IDYES {
        return;
    }
    if item.is_self {
        whisker_platform::settings::push_delete_instance(item.id);
        let _ = with_active(|state| state.done = true);
        return;
    }
    if !item.running {
        let _ = std::fs::remove_dir_all(Path::new(&data_dir).join("instances").join(&item.id));
        let _ = std::fs::remove_file(
            Path::new(&data_dir)
                .join("shared")
                .join("peers")
                .join(format!("{}.json", item.id)),
        );
    } else {
        whisker_platform::settings::push_delete_instance(item.id.clone());
    }
    let removed = with_active(|state| {
        let pos = state.instances.iter().position(|it| it.id == item.id)?;
        state.instances.remove(pos);
        state.instance_names.remove(&item.id);
        if item.running && !state.stop_instance_ids.contains(&item.id) {
            state.stop_instance_ids.push(item.id.clone());
        }
        Some(pos)
    })
    .flatten();
    if let Some(pos) = removed {
        unsafe {
            SendMessageW(list, LB_DELETESTRING_MSG, Some(WPARAM(pos)), None);
            sync_selected_instance_name(hwnd);
        }
    }
}
