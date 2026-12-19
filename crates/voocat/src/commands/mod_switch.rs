//! mod 的停用、启用与卸载：在 mods 目录里放或拿走记号文件，或安全移除外部 mod 目录，再让运行中的实例重载。
//! 停用与启用对盘上与内置 mod 通用；卸载仅允许移除合法外部 mod 目录，并清理已知启用记录与残留停用标记。

use std::{fs, io, path::Path};

use serde_json::json;

use crate::cli::Opts;

#[cfg(test)]
mod tests;

fn switch(id: Option<&str>, disable: bool, opts: &Opts, json: bool) -> io::Result<i32> {
    let Some(id) = id else {
        return Err(crate::cli::usage(if disable {
            "mod disable 要给一个 mod 的 id".to_string()
        } else {
            "mod enable 要给一个 mod 的 id".to_string()
        }));
    };
    let dirs = whisker_core::paths::AppDirs::detect()?;
    let mods = dirs.mods_dir();
    // id 不合规的是用法错误，不让它在 mods 目录外建文件。
    whisker_mod::ModHost::set_disabled(&mods, id, disable)?;
    let value = json!({"ok": true, "id": id, "disabled": disable});
    let (value, hint) =
        crate::commands::pack::note_notify(value, &crate::commands::pack::notify_running(opts));
    if json {
        println!("{value}");
    } else if disable {
        println!("已停用 {id}，{hint}");
    } else {
        println!("已启用 {id}，{hint}");
    }
    Ok(0)
}

fn validate_remove_id(id: &str) -> io::Result<()> {
    if !whisker_mod::manifest::is_safe_id(id) {
        return Err(crate::cli::usage(format!("mod remove 的 id 不合规：{id}")));
    }
    if crate::builtin::all().iter().any(|b| b.id == id) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{id} 是内置 mod，不能卸载；如需停用请用 voocat mod disable {id}"),
        ));
    }
    Ok(())
}

/// 从指定 `mods_dir` 安全卸载外部 mod，先校验 id 与真实目录，再清理已知启用记录、删除目录并移除残留停用标记。
pub(crate) fn remove_from(mods_dir: &Path, id: &str) -> io::Result<()> {
    validate_remove_id(id)?;
    let target = mods_dir.join(id);
    let meta = fs::symlink_metadata(&target).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            io::Error::new(io::ErrorKind::NotFound, format!("找不到外部 mod：{id}"))
        } else {
            io::Error::new(e.kind(), format!("读取 {} 失败：{e}", target.display()))
        }
    })?;
    if meta.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} 是符号链接，拒绝卸载", target.display()),
        ));
    }
    if !meta.file_type().is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} 不是 mod 目录，拒绝卸载", target.display()),
        ));
    }
    // 先移除已知启用记录，避免删除瞬间并发重载误报“已启用外部 mod 丢失”。
    whisker_mod::ModHost::forget_known_enabled(mods_dir, id)
        .map_err(|e| io::Error::new(e.kind(), format!("清理已知启用记录失败：{e}")))?;
    fs::remove_dir_all(&target)
        .map_err(|e| io::Error::new(e.kind(), format!("删除 {} 失败：{e}", target.display())))?;
    whisker_mod::ModHost::set_disabled(mods_dir, id, false)
        .map_err(|e| io::Error::new(e.kind(), format!("清理停用标记失败：{e}")))?;
    Ok(())
}

/// `voocat mod disable <id>`：停用一个 mod。实例在跑的话顺手让它重载。
pub fn disable(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    switch(id, true, opts, json)
}

/// `voocat mod enable <id>`：恢复一个停用着的 mod。
pub fn enable(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    switch(id, false, opts, json)
}

/// `voocat mod remove <id>`：卸载一个外部 mod 并清理状态记录。实例在跑的话顺手让它重载。
pub fn remove(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let Some(id) = id else {
        return Err(crate::cli::usage(
            "mod remove 要给一个 mod 的 id".to_string(),
        ));
    };
    validate_remove_id(id)?;
    let dirs = whisker_core::paths::AppDirs::detect()?;
    let mods = dirs.mods_dir();
    remove_from(&mods, id)?;
    let value = json!({"ok": true, "id": id, "removed": true});
    let (value, hint) =
        crate::commands::pack::note_notify(value, &crate::commands::pack::notify_running(opts));
    if json {
        println!("{value}");
    } else {
        println!("已卸载 {id}，{hint}");
    }
    Ok(0)
}
