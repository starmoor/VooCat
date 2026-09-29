//! mod 的停用与启用：在 mods 目录里放或拿走一个记号文件，再让运行中的实例重载。
//! 盘上的 mod 与内置的 mod 一个办法，停用不删文件，拿走记号就回来。

use std::io;

use serde_json::json;

use crate::cli::Opts;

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
    let mut value = json!({"ok": true, "id": id, "disabled": disable});
    let (noted, hint) =
        crate::commands::pack::note_notify(value, &crate::commands::pack::notify_running(opts));
    value = noted;
    if json {
        println!("{value}");
    } else if disable {
        println!("已停用 {id}，{hint}");
    } else {
        println!("已启用 {id}，{hint}");
    }
    Ok(0)
}

/// `voocat mod disable <id>`：停用一个 mod。实例在跑的话顺手让它重载。
pub fn disable(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    switch(id, true, opts, json)
}

/// `voocat mod enable <id>`：恢复一个停用着的 mod。
pub fn enable(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    switch(id, false, opts, json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_required_and_checked_before_touching_the_mods_dir() {
        let opts = crate::cli::Opts::parse(&[], &[], &[]).unwrap();
        for run in [
            disable as fn(Option<&str>, &Opts, bool) -> io::Result<i32>,
            enable,
        ] {
            let error = run(None, &opts, false).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
            // 会爬出 mods 目录的 id 是用法错误，不会去建记号文件，也不会去连实例。
            let error = run(Some("../escape"), &opts, false).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
        }
    }
}
