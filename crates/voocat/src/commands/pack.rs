//! mod 包的导入与导出：把别人发来的 zip 装进 mods 目录，把装着的 mod 打成 zip 发给别人。
//! 解包与路径检查在 `whisker_mod::pack`。这里管的是落位、换掉旧版、装完当场验一遍、通知实例重载。
//! 子模块导航：导出落盘、重载通知与 CLI 入口 `cli`，单元测试 `tests`。

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use whisker_mod::{PackLimits, pack};

mod cli;
#[cfg(test)]
use crate::commands::control::classify_reload as classify;
#[cfg(test)]
pub use cli::export_to;
#[cfg(test)]
use cli::{Notified, export_from, import_into};
pub use cli::{export, import};
pub(crate) use cli::{note_notify, notify_running};
#[cfg(test)]
use serde_json::json;

/// 导入时的暂存目录与换下来的旧版，名字都以这个开头，装载 mod 时跳过。
const STAGING_PREFIX: &str = ".staging-";
const REPLACED_PREFIX: &str = ".replaced-";
/// 导入锁。与提醒表的锁同一套，文件是 mods 目录里的 `.import.lock`，点开头，装载时跳过。
const IMPORT_LOCK: &str = ".import";
/// 等导入锁的上限。导入本身一两秒就完，等不到就是另一个导入卡住了。
const IMPORT_LOCK_WAIT: Duration = crate::reminders::LOCK_WAIT;

/// 装进去之后的样子，给命令行回报用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub version: String,
    pub dir: PathBuf,
    /// 装成了，但有一步收尾没办成，比如换下来的旧版没删掉。不影响用，要说给人听。
    pub warning: Option<String>,
}

/// 暂存目录，离开作用域时连同里面的东西一起删掉，导入中途出错也不留半个目录。
struct Staging(PathBuf);

impl Staging {
    fn new(path: PathBuf) -> io::Result<Staging> {
        // 进来之前已经清过场。这里已经有了就是没清掉，不能往旧东西上叠着解包。
        fs::create_dir(&path)?;
        Ok(Staging(path))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn io_message(what: impl std::fmt::Display, e: std::io::Error) -> String {
    format!("{what}：{e}")
}

/// 把 `zip` 里的 mod 装进 `mods_dir`。同 id 的已经在时，`force` 为真才换掉，否则报错。
/// 装完当场验一遍：验不过就把旧的放回去，mods 目录里不留装不上的东西。
pub fn install(mods_dir: &Path, zip: &[u8], force: bool) -> Result<Installed, String> {
    install_waiting(mods_dir, zip, force, IMPORT_LOCK_WAIT)
}

/// `install` 的正文，等锁的上限由调用方给，测试给短的。
fn install_waiting(
    mods_dir: &Path,
    zip: &[u8],
    force: bool,
    lock_wait: Duration,
) -> Result<Installed, String> {
    fs::create_dir_all(mods_dir).map_err(|e| io_message("mods 目录建不出来", e))?;
    // 一次只放一个导入进来。两个同时跑的话各干各的：都把旧版挪开、都往原位放新的，谁赢看时序；
    // 验不过要撤回的那一边，旧版可能刚被另一边当成“多余的”删掉。
    let _lock = crate::reminders::acquire_lock(&mods_dir.join(IMPORT_LOCK), lock_wait)
        .map_err(|e| format!("另一个 voocat mod import 可能正在跑：{e}"))?;
    sweep_staging(mods_dir);
    let staging = Staging::new(mods_dir.join(format!("{STAGING_PREFIX}{}", std::process::id())))
        .map_err(|e| io_message("建暂存目录失败", e))?;
    pack::unpack(zip, &staging.0, PackLimits::default()).map_err(|e| e.to_string())?;
    let found = pack::find_mod_dir(&staging.0).map_err(|e| e.to_string())?;
    let manifest = whisker_mod::manifest::load(&found).map_err(|e| e.to_string())?;
    // 套了一层文件夹的包，文件夹名常常不是 id。装进去时一律按 id 起名，装载时要求目录名等于 id。
    let target = mods_dir.join(&manifest.id);
    // 上次导入中途被打断，旧版可能还躺在换下来的名字里。先把它放回去，再谈换不换。
    put_back_interrupted(mods_dir, &manifest.id, &target)?;
    if target.exists() && !force {
        return Err(format!("已经装着 {}，要换掉加 --force", manifest.id));
    }
    // 旧版先挪到一边，新的验不过再挪回来。直接删的话，坏包一来旧版就没了。
    let old = if target.exists() {
        let trash = mods_dir.join(format!(
            "{REPLACED_PREFIX}{}-{}",
            manifest.id,
            std::process::id()
        ));
        // 同一个进程号留下的空壳。删不掉不要紧，下面挪进去时会把原因报出来。
        let _ = fs::remove_dir_all(&trash);
        // Windows 上有程序开着这个目录或里面的文件，比如资源管理器窗口、杀毒软件在扫，改名就被拒。
        // 错误里带上路径，人才知道去关哪一个。
        fs::rename(&target, &trash).map_err(|e| {
            io_message(
                format!(
                    "旧版 {} 挪不开，多半有程序开着这个目录，关掉再试",
                    target.display()
                ),
                e,
            )
        })?;
        Some(trash)
    } else {
        None
    };
    if let Err(e) = fs::rename(&found, &target) {
        let mut message = io_message(format!("新版放不进 {}", target.display()), e);
        if let Some(trash) = &old
            && let Err(restore) = fs::rename(trash, &target)
        {
            message.push_str(&format!(
                "；旧版没放回原处，还留在 {}：{restore}，下次导入 {} 时会先放回去",
                trash.display(),
                manifest.id
            ));
        }
        return Err(message);
    }
    let mut warning = None;
    match whisker_mod::ModHost::check(&target) {
        Ok(_) => {
            if let Some(trash) = &old
                && let Err(e) = fs::remove_dir_all(trash)
            {
                // 只占地方：装载时跳过点开头的目录，下次导入同一个 id 时会再清。
                warning = Some(format!(
                    "换下来的旧版 {} 没删掉：{e}，不碍事，下次导入 {} 时再清",
                    trash.display(),
                    manifest.id
                ));
            }
        }
        Err(message) => {
            let left = take_back(&target, &staging.0.join("rejected"), old.as_deref());
            return Err(if left.is_empty() {
                format!("{} 装不上，已经撤回：{message}", manifest.id)
            } else {
                format!(
                    "{} 装不上，撤回没做全，{}：{message}",
                    manifest.id,
                    left.join("；")
                )
            });
        }
    }
    Ok(Installed {
        id: manifest.id,
        name: manifest.name,
        version: manifest.version,
        dir: target,
        warning,
    })
}

/// 上次导入到一半进程没了，暂存目录会留在 mods 里。握着导入锁时没有别的导入在跑，剩下的都是死的，顺手清掉。
/// 清不掉只占地方：装载 mod 时跳过点开头的目录。自己那一份清不掉的话，建暂存目录时会报出来。
fn sweep_staging(mods_dir: &Path) {
    let Ok(entries) = fs::read_dir(mods_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let stale = entry.file_type().is_ok_and(|ft| ft.is_dir())
            && entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(STAGING_PREFIX));
        if stale {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

/// 装完验不过，撤回到导入前的样子：新的挪回暂存目录随它一起删掉，旧的放回原处。
/// 返回没办成的步骤，空的就是全办成了。吞掉的话报出去的是“已经撤回”，盘上却是坏的留在原位、旧版不知去向。
fn take_back(target: &Path, holding: &Path, old: Option<&Path>) -> Vec<String> {
    let mut left = Vec::new();
    if let Err(e) = fs::rename(target, holding) {
        left.push(format!(
            "装不上的新版还在 {}：{e}，删掉它",
            target.display()
        ));
    }
    if let Some(trash) = old
        && let Err(e) = fs::rename(trash, target)
    {
        left.push(format!(
            "旧版还在 {}：{e}，把它改回 {} 就回来了",
            trash.display(),
            target.display()
        ));
    }
    left
}

/// 上次导入 `id` 时被打断，旧版还留在换下来的目录 `.replaced-<id>-<进程号>` 里。把它放回 `target`。
/// 旧版已经在了，换下来的那份就是多余的，删掉。
/// 名字的后半段必须是进程号：id 自己也带连字符，`night-owl-2` 换下来的 `.replaced-night-owl-2-999`
/// 以 `night-owl` 的前缀开头，光比前缀会把它当成别人的旧版放回原位，或者当成多余的删掉。
fn put_back_interrupted(mods_dir: &Path, id: &str, target: &Path) -> Result<(), String> {
    let prefix = format!("{REPLACED_PREFIX}{id}-");
    let entries = fs::read_dir(mods_dir)
        .and_then(|entries| entries.collect::<io::Result<Vec<_>>>())
        .map_err(|e| io_message("mods 目录读不出来", e))?;
    for entry in entries {
        let path = entry.path();
        let is_leftover = entry.file_type().is_ok_and(|ft| ft.is_dir())
            && entry.file_name().to_str().is_some_and(|name| {
                name.strip_prefix(&prefix)
                    .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
            });
        if !is_leftover {
            continue;
        }
        if target.exists() {
            let _ = fs::remove_dir_all(&path);
        } else if let Err(e) = fs::rename(&path, target) {
            return Err(io_message(
                format!("换下来的旧版 {} 放不回去", path.display()),
                e,
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
