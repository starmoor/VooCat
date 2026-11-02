//! mod 包的导入与导出：把别人发来的 zip 装进 mods 目录，把装着的 mod 打成 zip 发给别人。
//! 解包与路径检查在 `whisker_mod::pack`。这里管的是落位、换掉旧版、装完当场验一遍、通知实例重载。

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::{Value, json};
use whisker_mod::{PackLimits, manifest::is_safe_id, pack};

use crate::cli::Opts;

/// 压缩包本身的上限。解开后的上限在 `PackLimits`，包要整个读进内存，先在这里拦住。
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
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

/// 把 `dir` 这个 mod 目录打成 zip 写到 `out`。返回写了多少字节。
/// `out` 已经有了时要 `overwrite` 为真才盖，免得一次手滑盖掉别的东西。
pub fn export_to(dir: &Path, out: &Path, overwrite: bool) -> Result<u64, String> {
    if out.exists() && !overwrite {
        return Err(format!("{} 已经有了，要盖加 --force", out.display()));
    }
    let bytes = pack::pack_dir(dir, PackLimits::default()).map_err(|e| e.to_string())?;
    if overwrite {
        crate::settings::atomic_write(out, &bytes).map_err(|e| io_message(out.display(), e))?;
    } else {
        use std::io::Write as _;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(out)
            .map_err(|e| {
                if e.kind() == io::ErrorKind::AlreadyExists {
                    format!("{} 已经有了，要盖加 --force", out.display())
                } else {
                    io_message(out.display(), e)
                }
            })?;
        if let Err(e) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(out);
            return Err(io_message(out.display(), e));
        }
    }
    Ok(bytes.len() as u64)
}

/// 通知运行中的实例的结果（复用 `commands::control::ReloadStatus`）。
pub(crate) type Notified = crate::commands::control::ReloadStatus;
#[cfg(test)]
use crate::commands::control::classify_reload as classify;

pub(crate) fn notify_running(opts: &Opts) -> Notified {
    // 实例用 `--id` 选，与 status、stop、mod list 那一套同名。提醒的子命令里 `--id` 另有所指，才叫 `--instance`。
    let instance = opts
        .get("id")
        .unwrap_or(crate::commands::control::DEFAULT_ID);
    crate::commands::control::notify_reload(instance, "mod-reload")
}

pub(crate) fn note_notify(mut value: Value, notified: &Notified) -> (Value, String) {
    match notified {
        Notified::Reloaded => {
            value["notified"] = json!("reloaded");
            (value, "运行中的实例已经重载".to_string())
        }
        Notified::NotRunning => {
            value["notified"] = json!("not_running");
            (value, "实例没在跑，下次启动时才装".to_string())
        }
        Notified::NoAnswer(error) => {
            value["notified"] = json!("failed");
            value["notify_error"] = json!(error);
            (
                value,
                "实例没及时回应，改动在盘上了，请稍后用 voocat mod list 确认，未生效可再执行 voocat mod reload"
                    .to_string(),
            )
        }
        Notified::Failed(error) => {
            value["notified"] = json!("failed");
            value["notify_error"] = json!(error);
            (value, format!("实例没通知到，重启实例才装：{error}"))
        }
    }
}

fn mods_dir() -> io::Result<PathBuf> {
    let dirs = whisker_core::paths::AppDirs::detect()?;
    let dir = dirs.mods_dir();
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// `voocat mod import <zip>`：装一个 mod 包。装完让运行中的实例重载，`--id` 选实例。
pub fn import(zip: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    use std::io::Read as _;
    let Some(zip) = zip else {
        return Err(crate::cli::usage("mod import 要给一个 zip 文件".into()));
    };
    let path = PathBuf::from(zip);
    let meta = fs::metadata(&path)
        .map_err(|e| io::Error::other(format!("{} 读不出来：{e}", path.display())))?;
    if !meta.is_file() {
        return Err(io::Error::other(format!(
            "{} 不是一个普通文件",
            path.display()
        )));
    }
    let size = meta.len();
    if size > MAX_ARCHIVE_BYTES {
        return Err(io::Error::other(format!(
            "{} 有 {size} 字节，mod 包最多 {MAX_ARCHIVE_BYTES}",
            path.display()
        )));
    }
    let file = fs::File::open(&path)
        .map_err(|e| io::Error::other(format!("{} 读不出来：{e}", path.display())))?;
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(MAX_ARCHIVE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| io::Error::other(format!("{} 读不出来：{e}", path.display())))?;
    if bytes.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err(io::Error::other(format!(
            "{} 超过上限，mod 包最多 {MAX_ARCHIVE_BYTES} 字节",
            path.display()
        )));
    }
    import_into(&mods_dir()?, &bytes, opts, json)
}

/// `import` 读完文件之后的部分：装进 `mods_dir`，通知实例，回报。拆开来是为了能对着临时目录测。
pub(crate) fn import_into(
    mods_dir: &Path,
    bytes: &[u8],
    opts: &Opts,
    json: bool,
) -> io::Result<i32> {
    let installed = install(mods_dir, bytes, opts.has("force")).map_err(io::Error::other)?;
    let mut value = json!({
        "ok": true,
        "id": installed.id,
        "name": installed.name,
        "version": installed.version,
        "dir": whisker_core::paths::display_path(&installed.dir),
    });
    if let Some(warning) = &installed.warning {
        value["warning"] = json!(warning);
    }
    let (value, hint) = note_notify(value, &notify_running(opts));
    if json {
        println!("{value}");
    } else {
        println!(
            "{} {} {} 装进了 {}，{hint}",
            installed.id,
            installed.name,
            installed.version,
            whisker_core::paths::display_path(&installed.dir)
        );
        if let Some(warning) = &installed.warning {
            eprintln!("voocat: {warning}");
        }
    }
    Ok(0)
}

/// `voocat mod export <id>`：把装着的 mod 打成 zip，`--out` 给路径，不给就是当前目录下的 `<id>.zip`。
/// 目标已经有了要 `--force` 才盖，`--out` 是自己指定的也一样：指定了放哪，不等于要盖掉它。
pub fn export(id: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let Some(id) = id else {
        return Err(crate::cli::usage("mod export 要给一个 mod 的 id".into()));
    };
    // id 会拼进路径，不合规的直接当用法错误，不让它爬出 mods 目录。
    if !is_safe_id(id) {
        return Err(crate::cli::usage(format!("mod export 的 id 不合规：{id}")));
    }
    let dir = whisker_core::paths::AppDirs::detect()?.mods_dir();
    export_from(&dir, id, opts, json)
}

/// `export` 认过 id 之后的部分，对着 `mods_dir` 干活。拆开来是为了能对着临时目录测。
pub(crate) fn export_from(mods_dir: &Path, id: &str, opts: &Opts, json: bool) -> io::Result<i32> {
    let dir = mods_dir.join(id);
    if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_dir()) {
        return Err(io::Error::other(format!(
            "{} 不是一个 mod 目录",
            dir.display()
        )));
    }
    let given = opts.get("out");
    let out = given
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("{id}.zip")));
    let bytes = export_to(&dir, &out, opts.has("force")).map_err(io::Error::other)?;
    let shown = whisker_core::paths::display_path(&out);
    if json {
        println!(
            "{}",
            json!({"ok": true, "id": id, "path": shown, "bytes": bytes})
        );
    } else {
        println!("{id} 打成了 {shown}，{bytes} 字节");
    }
    Ok(0)
}

#[cfg(test)]
mod tests;
