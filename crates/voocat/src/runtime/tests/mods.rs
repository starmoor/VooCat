//! 运行时里 mod 这条线的测试里钩子、装载、说话排队、`mod list` 与 `reload` 这部分。
//! 工具、`sim-tool` 与现状快照在 `mod_tools.rs`，两个文件共用这里的助手。
//! 子模块导航：钩子与排队测试 `hooks`、装载重载与熔断测试 `lifecycle`。

use std::{path::PathBuf, time::Duration};

use whisker_core::time::MonoMs;

use super::*;
use crate::runtime::mods::Mods;

/// 一个 mods 目录，测试各自往里写。名字带 pid 与序号，并行跑与上次残留都不会撞。
pub(super) fn mods_dir(tag: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "voocat-runtime-mods-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

pub(super) fn write_mod(root: &std::path::Path, id: &str, manifest: &str, init: &str) {
    let dir = root.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("mod.toml"),
        format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\n{manifest}"),
    )
    .unwrap();
    std::fs::write(dir.join("init.lua"), init).unwrap();
}

pub(super) fn clean(root: &std::path::Path) {
    let _ = std::fs::remove_dir_all(root);
}

/// 一个装着 mod 的实例，没有窗口。
pub(super) fn app_with_mods(root: &std::path::Path) -> (App, Receiver<ControlRequest>) {
    let (mut app, rx) = app(monitors(), Point::new(0, 0), None);
    let (mods, reports) = Mods::load_disk(root.to_path_buf(), &app.clock);
    app.mods = mods;
    app.note_mod_reports(&reports);
    app.sync_mod_context();
    (app, rx)
}

/// 等后台线程把提醒表写到 `count` 条，最多五秒。
pub(super) fn wait_for_entries(path: &std::path::Path, count: usize) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let have = crate::reminders::load(path)
            .map(|entries| entries.len())
            .unwrap_or(0);
        if have >= count {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "后台线程没把提醒写进去"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

/// 让气泡立刻收掉：截止时刻设成零。
pub(super) fn clear_bubble(app: &mut App) {
    app.world.say("", MonoMs(0), 0);
}

mod hooks;
mod lifecycle;
