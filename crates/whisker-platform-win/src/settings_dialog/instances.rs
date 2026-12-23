//! 设置面板 Card 4「实例管理」交互逻辑：选中回填猫名、按实例改名、停止实例与安全删除。
//! 子模块导航：猫名校验与实例改名 `rename`。

use std::path::Path;

use windows::core::PCWSTR;

use whisker_render::ui::controls::ButtonKind;

use crate::ui::SurfaceRole;

use super::controls::{Builder, R_CAT_NAME, R_INST_LIST, br};
use super::*;

mod rename;
pub(super) use rename::handle_rename_instance;

/// 构建 Page 0 Card 1「多猫实例」列表、按钮与猫名输入控件。
pub(super) unsafe fn populate_instances_card(b: &Builder, view: &SettingsView) {
    // SAFETY: 调用方已创建父对话框并在 UI 线程填充子控件。
    unsafe {
        b.label(ID_SEC_INST, "多猫实例", br(212, 198, 88, 18), true);
        let _ = b.button(
            ID_INST_NEW,
            "新开一只猫",
            br(648, 194, 96, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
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
            (ID_INST_STOP, "停止选中", 226, ButtonKind::Secondary),
            (ID_INST_DEL, "删除实例", 258, ButtonKind::Destructive),
        ] {
            let _ = b.button(id, label, br(648, y, 96, 26), kind, SurfaceRole::Card);
        }
        b.label(ID_LBL_CAT_NAME, "猫名", br(212, 300, 44, 18), false);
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
            br(648, 296, 96, 26),
            ButtonKind::Secondary,
            SurfaceRole::Card,
        );
    }
}

pub(super) unsafe fn handle_stop_instance(hwnd: HWND) {
    let Some(list) = (unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_INST_LIST) }) else {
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
    let (Some(list), Some(edit)) = (
        unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_INST_LIST) },
        unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_CAT_NAME) },
    ) else {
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

pub(super) unsafe fn handle_delete_instance(hwnd: HWND) {
    let Some(list) = (unsafe { crate::settings_dialog::get_ctrl(hwnd, ID_INST_LIST) }) else {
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
