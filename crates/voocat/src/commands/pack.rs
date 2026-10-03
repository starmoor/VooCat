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
        let stale = path.is_dir()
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
        let is_leftover = path.is_dir()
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
    fs::write(out, &bytes).map_err(|e| io_message(out.display(), e))?;
    Ok(bytes.len() as u64)
}

/// 通知运行中的实例的结果。没在跑不算错，但要说清楚 mod 要等下次启动才装。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Notified {
    Reloaded,
    NotRunning,
    /// 连上了实例，它却没在等的那几秒里回话：主循环忙着，比如菜单开着、正在重载。
    /// 请求还在它那边排着，忙完会办，不用重启。
    NoAnswer(String),
    /// 实例没收到，或者回了错，比如它正在退出。
    Failed(String),
}

pub(crate) fn notify_running(opts: &Opts) -> Notified {
    // 实例用 `--id` 选，与 status、stop、mod list 那一套同名。提醒的子命令里 `--id` 另有所指，才叫 `--instance`。
    let instance = opts.get("id").unwrap_or("cat-1");
    classify(crate::commands::control::call_id(
        instance,
        json!({"cmd": "mod-reload"}),
    ))
}

/// 一条重载请求的结局。没回上话有两种来路：命令行这边先等满 5 秒，或者实例的管道线程替主循环回了超时，
/// 两头的 5 秒前后脚到。哪种都只是主循环忙着，请求还在它那边排着，办是会办的。
fn classify(result: io::Result<Value>) -> Notified {
    match result {
        Ok(_) => Notified::Reloaded,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Notified::NotRunning,
        Err(e)
            if e.kind() == io::ErrorKind::TimedOut
                || e.to_string().contains(crate::runtime::LOOP_NO_ANSWER) =>
        {
            Notified::NoAnswer(e.to_string())
        }
        Err(e) => Notified::Failed(e.to_string()),
    }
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
                "实例没及时回应，改动在盘上了，重载还排在它那里；稍后用 voocat mod list 确认"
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
    let Some(zip) = zip else {
        return Err(crate::cli::usage("mod import 要给一个 zip 文件".into()));
    };
    let path = PathBuf::from(zip);
    let size = fs::metadata(&path)
        .map_err(|e| io::Error::other(format!("{} 读不出来：{e}", path.display())))?
        .len();
    if size > MAX_ARCHIVE_BYTES {
        return Err(io::Error::other(format!(
            "{} 有 {size} 字节，mod 包最多 {MAX_ARCHIVE_BYTES}",
            path.display()
        )));
    }
    let bytes = fs::read(&path)
        .map_err(|e| io::Error::other(format!("{} 读不出来：{e}", path.display())))?;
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
    if !dir.is_dir() {
        return Err(io::Error::other(format!(
            "{} 不是一个 mod 目录",
            dir.display()
        )));
    }
    let given = opts.get("out");
    let out = PathBuf::from(given.unwrap_or(&format!("{id}.zip")));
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
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "voocat-install-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    /// 一个套着文件夹的 mod 包，文件夹名故意不等于 id。
    fn wrapped_zip(root: &Path, init: &str, extra: &str) -> Vec<u8> {
        mod_zip(root, "night-owl", init, extra)
    }

    /// 一个套着文件夹的 mod 包，id 由清单定。
    fn mod_zip(root: &Path, id: &str, init: &str, extra: &str) -> Vec<u8> {
        let src = root.join("src");
        write(
            &src.join("download-main/mod.toml"),
            &format!(
                "id = \"{id}\"\nname = \"夜猫子\"\nversion = \"0.2.0\"\npermissions = [\"speak\"]\n"
            ),
        );
        write(&src.join("download-main/init.lua"), init);
        write(&src.join("readme.txt"), extra);
        pack::pack_dir(&src, PackLimits::default()).unwrap()
    }

    const FINE_INIT: &str = "voocat.on(\"signal\", function() end)";

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_wrapped_zip_lands_under_its_id() {
        let root = scratch("wrapped");
        let mods = root.join("mods");
        let zip = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "说明");
        let installed = install(&mods, &zip, false).unwrap();
        assert_eq!(installed.id, "night-owl");
        assert_eq!(installed.name, "夜猫子");
        assert_eq!(installed.version, "0.2.0");
        // 文件夹叫 download-main，装进去后目录名是 id；暂存目录用完就删。
        assert_eq!(names(&mods), ["night-owl"]);
        assert_eq!(names(&mods.join("night-owl")), ["init.lua", "mod.toml"]);
    }

    #[test]
    fn an_existing_mod_is_replaced_only_with_force() {
        let root = scratch("replace");
        let mods = root.join("mods");
        let good = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "v1");
        let installed = install(&mods, &good, false).unwrap();
        assert!(installed.dir.is_dir());
        write(&mods.join("night-owl/stale.txt"), "上一版的文件");
        let again = wrapped_zip(
            &root,
            "voocat.tool { name = \"x\", description = \"d\", run = function() end }",
            "v2",
        );
        assert!(
            install(&mods, &again, false)
                .unwrap_err()
                .contains("--force")
        );
        assert!(
            mods.join("night-owl/stale.txt").is_file(),
            "没加 --force 不该动旧的"
        );
        let replaced = install(&mods, &again, true).unwrap();
        assert_eq!(replaced.version, "0.2.0");
        // 换掉是整个目录换，上一版多出来的文件不留下。
        assert_eq!(names(&replaced.dir), ["init.lua", "mod.toml"]);
        assert_eq!(names(&mods), ["night-owl"]);
    }

    #[test]
    fn a_broken_package_is_taken_back_and_the_old_mod_survives() {
        let root = scratch("broken");
        let mods = root.join("mods");
        let good = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "v1");
        install(&mods, &good, false).unwrap();
        let before = fs::read_to_string(mods.join("night-owl/init.lua")).unwrap();
        // 装到没有旧版的目录里：撤回后 mods 目录里什么都不留。
        let fresh = root.join("fresh");
        let bad = wrapped_zip(&root, "this is not lua", "坏包");
        let error = install(&fresh, &bad, false).unwrap_err();
        assert!(
            error.contains("装不上") && error.contains("撤回"),
            "{error}"
        );
        assert!(names(&fresh).is_empty(), "{:?}", names(&fresh));
        // 强行换掉好的：坏的撤回，好的原样在。
        let error = install(&mods, &bad, true).unwrap_err();
        assert!(error.contains("撤回"), "{error}");
        assert_eq!(
            fs::read_to_string(mods.join("night-owl/init.lua")).unwrap(),
            before
        );
        assert_eq!(names(&mods), ["night-owl"], "换下来的旧版不该留在目录里");
    }

    #[test]
    fn a_replaced_dir_left_by_an_interrupted_import_is_put_back() {
        let root = scratch("interrupted");
        let mods = root.join("mods");
        // 上次换到一半进程没了：旧版在换下来的目录里，原位空着。
        write(
            &mods.join(".replaced-night-owl-999/mod.toml"),
            "id = \"night-owl\"\n",
        );
        write(&mods.join(".staging-777/junk"), "x");
        let zip = wrapped_zip(&root, FINE_INIT, "v2");
        install(&mods, &zip, false).unwrap_err();
        // 旧版回到了原位，所以这次不加 --force 装不上；它还在。
        assert!(mods.join("night-owl/mod.toml").is_file());
        assert!(!mods.join(".replaced-night-owl-999").exists());
        // 别的进程留下的暂存目录清掉了，锁用完也放掉。
        assert!(!mods.join(".staging-777").exists());
        assert!(!mods.join(".import.lock").exists());
        // 加上 --force 才换掉。
        install(&mods, &zip, true).unwrap();
        assert!(
            fs::read_to_string(mods.join("night-owl/init.lua"))
                .unwrap()
                .contains("voocat.on")
        );
    }

    #[test]
    fn a_replaced_dir_belongs_to_its_own_id_only() {
        let root = scratch("replaced-ids");
        let mods = root.join("mods");
        // 上次换 night-owl-2 到一半进程没了，它的旧版躺在换下来的目录里。
        // id 里带连字符，这个名字正好以 night-owl 的前缀开头。
        write(
            &mods.join(".replaced-night-owl-2-999/mod.toml"),
            "id = \"night-owl-2\"\n",
        );
        write(&mods.join(".replaced-night-owl-2-999/init.lua"), "-- 旧版");
        let owl = mod_zip(&root, "night-owl", FINE_INIT, "v1");
        install(&mods, &owl, false).unwrap();
        // 不是它的旧版：没被放回 night-owl 的原位，也没被当成多余的删掉。
        assert!(mods.join(".replaced-night-owl-2-999/init.lua").is_file());
        assert_eq!(names(&mods), [".replaced-night-owl-2-999", "night-owl"]);
        assert!(
            fs::read_to_string(mods.join("night-owl/init.lua"))
                .unwrap()
                .contains("voocat.on")
        );
        // 换掉 night-owl 时照样不动它。
        install(&mods, &owl, true).unwrap();
        assert!(mods.join(".replaced-night-owl-2-999/init.lua").is_file());
        // 轮到 night-owl-2 自己：旧版放回原位，不加 --force 就装不上。
        let owl2 = mod_zip(&root, "night-owl-2", FINE_INIT, "v1");
        assert!(
            install(&mods, &owl2, false)
                .unwrap_err()
                .contains("--force")
        );
        assert_eq!(
            fs::read_to_string(mods.join("night-owl-2/init.lua")).unwrap(),
            "-- 旧版"
        );
        assert!(!mods.join(".replaced-night-owl-2-999").exists());
    }

    #[test]
    fn two_imports_of_one_id_end_in_one_consistent_version() {
        let root = scratch("concurrent");
        let mods = root.join("mods");
        install(&mods, &wrapped_zip(&root, FINE_INIT, "v1"), false).unwrap();
        // 一个好包、一个坏包同时换同一个 mod。没有锁的话两边各挪各的：坏的那边验不过要撤回，
        // 旧版可能刚好被好的那边当成多余的删掉，或者坏的留在原位。
        let good = mod_zip(&root, "night-owl", FINE_INIT, "v2");
        let bad = mod_zip(&root, "night-owl", "this is not lua", "坏包");
        let race = |zip: Vec<u8>| {
            let mods = mods.clone();
            std::thread::spawn(move || install(&mods, &zip, true).map(|_| ()))
        };
        let good = race(good);
        let bad = race(bad).join().unwrap();
        let good = good.join().unwrap();
        assert!(bad.is_err(), "坏包不该装上");
        assert!(good.is_ok(), "{good:?}");
        // 留下的是好的那一版，目录里没有换下来的、暂存的、锁的残留。
        assert_eq!(names(&mods), ["night-owl"]);
        assert!(
            fs::read_to_string(mods.join("night-owl/init.lua"))
                .unwrap()
                .contains("voocat.on")
        );
    }

    #[test]
    fn a_lock_left_by_a_dead_import_does_not_block_the_next_one() {
        let root = scratch("stale-lock");
        let mods = root.join("mods");
        fs::create_dir_all(&mods).unwrap();
        let lock = mods.join(".import.lock");
        // 拿着锁的进程死在导入途中，锁文件放够久了。
        fs::write(&lock, "123 0").unwrap();
        let file = fs::OpenOptions::new().write(true).open(&lock).unwrap();
        file.set_modified(
            std::time::SystemTime::now()
                - crate::reminders::LOCK_STALE_AFTER
                - Duration::from_secs(1),
        )
        .unwrap();
        drop(file);
        install(&mods, &wrapped_zip(&root, FINE_INIT, "v1"), false).unwrap();
        assert!(!lock.exists());
        assert_eq!(names(&mods), ["night-owl"]);
    }

    #[test]
    fn take_back_names_what_it_could_not_undo() {
        let root = scratch("take-back");
        // 撤回的两步都没办成：报出去的话要点名哪一份还在哪，不能还是一句“已经撤回”。
        let left = take_back(
            &root.join("night-owl"),
            &root.join("rejected"),
            Some(&root.join(".replaced-night-owl-9")),
        );
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(left[0].contains("装不上的新版还在"), "{left:?}");
        assert!(
            left[1].contains("旧版还在") && left[1].contains("改回"),
            "{left:?}"
        );
        // 两步都办成时什么都不留。
        let dir = root.join("mods");
        fs::create_dir_all(dir.join("night-owl")).unwrap();
        fs::create_dir_all(dir.join(".replaced-night-owl-9")).unwrap();
        fs::create_dir_all(dir.join("staging")).unwrap();
        write(
            &dir.join(".replaced-night-owl-9/mod.toml"),
            "id = \"night-owl\"\n",
        );
        assert!(
            take_back(
                &dir.join("night-owl"),
                &dir.join("staging/rejected"),
                Some(&dir.join(".replaced-night-owl-9")),
            )
            .is_empty()
        );
        assert!(dir.join("staging/rejected").is_dir());
        assert!(dir.join("night-owl/mod.toml").is_file());
        assert!(!dir.join(".replaced-night-owl-9").exists());
    }

    #[test]
    fn an_import_that_cannot_get_the_lock_says_so() {
        let root = scratch("busy-lock");
        let mods = root.join("mods");
        fs::create_dir_all(&mods).unwrap();
        // 另一个导入正拿着锁：等不到就报出来，不动盘上的东西。
        fs::write(mods.join(".import.lock"), "123 0").unwrap();
        let zip = wrapped_zip(&root, FINE_INIT, "v1");
        let error = install_waiting(&mods, &zip, false, Duration::from_millis(100)).unwrap_err();
        assert!(error.contains("mod import"), "{error}");
        assert_eq!(names(&mods), [".import.lock"]);
        assert!(mods.join(".import.lock").is_file(), "别人的锁不能删");
    }

    #[test]
    fn export_writes_a_zip_that_installs_back() {
        let root = scratch("export");
        let mods = root.join("mods");
        let zip = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "v1");
        let installed = install(&mods, &zip, false).unwrap();
        let out = root.join("send.zip");
        let bytes = export_to(&installed.dir, &out, false).unwrap();
        assert!(bytes > 100);
        // 再导一次不盖，要显式允许。
        assert!(
            export_to(&installed.dir, &out, false)
                .unwrap_err()
                .contains("--force")
        );
        // 导出的包能原样装进另一个 mods 目录，内容一样。
        let other = root.join("other");
        let back = install(&other, &fs::read(&out).unwrap(), false).unwrap();
        assert_eq!(names(&back.dir), ["init.lua", "mod.toml"]);
        assert_eq!(
            fs::read_to_string(back.dir.join("init.lua")).unwrap(),
            fs::read_to_string(installed.dir.join("init.lua")).unwrap()
        );
    }

    #[test]
    fn export_needs_force_to_overwrite_even_with_out() {
        let root = scratch("cli-export");
        let mods = root.join("mods");
        let zip = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "v1");
        install(&mods, &zip, false).unwrap();
        let opts = |args: &[&str]| crate::cli::Opts::parse(args, &["out"], &["force"]).unwrap();
        let out = root.join("send.zip");
        let shown = out.to_string_lossy().into_owned();
        // --out 说的是放哪，不是同意盖掉。导到同一个地方第二次要 --force。
        export_from(&mods, "night-owl", &opts(&["--out", &shown]), false).unwrap();
        let error = export_from(&mods, "night-owl", &opts(&["--out", &shown]), false)
            .unwrap_err()
            .to_string();
        assert!(error.contains("--force"), "{error}");
        export_from(
            &mods,
            "night-owl",
            &opts(&["--out", &shown, "--force"]),
            false,
        )
        .unwrap();
        // 盘上没有的 id 是运行失败，不是用法错误。
        assert_eq!(
            export_from(&mods, "nope", &opts(&[]), false)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Other
        );
    }

    #[test]
    fn import_takes_the_instance_from_id() {
        let root = scratch("cli-import");
        let zip = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "v1");
        let opts = |flags: &[&str]| {
            let mut args = vec!["--id", "cat-no-such-instance"];
            args.extend(flags);
            crate::cli::Opts::parse(&args, &["id"], &["force"]).unwrap()
        };
        // 实例用 --id 选，跟 mod list、status 一个名字。指向没在跑的实例不算错。
        assert_eq!(notify_running(&opts(&[])), Notified::NotRunning);
        let other = root.join("other");
        fs::create_dir_all(&other).unwrap();
        import_into(&other, &zip, &opts(&[]), false).unwrap();
        assert!(other.join("night-owl/init.lua").is_file());
        // 已经装着时不加 --force 报错，加 --force 才换。
        assert_eq!(
            import_into(&other, &zip, &opts(&[]), false)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Other
        );
        import_into(&other, &zip, &opts(&["--force"]), false).unwrap();
        assert_eq!(names(&other), ["night-owl"]);
    }

    #[test]
    fn export_refuses_ids_that_could_crawl_out_of_the_mods_dir() {
        let root = scratch("escape");
        fs::create_dir_all(root.join("mods")).unwrap();
        for id in ["..", "a/b", "C:", ""] {
            let opts = crate::cli::Opts::parse(&["--out", "x.zip"], &["out"], &[]).unwrap();
            let error = export(Some(id), &opts, false).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{id:?}");
        }
        // 没给 id、没给 zip 都是用法错误。
        let opts = crate::cli::Opts::parse(&[], &[], &[]).unwrap();
        assert_eq!(
            export(None, &opts, false).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            import(None, &opts, false).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn notify_results_are_spelled_out() {
        let (value, hint) = note_notify(json!({"ok": true}), &Notified::NotRunning);
        assert_eq!(value["notified"], "not_running");
        assert!(hint.contains("下次启动"), "{hint}");
        let (value, hint) = note_notify(
            json!({"ok": true}),
            &Notified::Failed("实例报错：实例正在退出".into()),
        );
        assert_eq!(value["notified"], "failed");
        assert_eq!(value["notify_error"], "实例报错：实例正在退出");
        assert!(hint.contains("重启实例"), "{hint}");
        // 实例连上了却没及时回话：主循环忙着，重载还排在它那里。不该叫人重启，该叫人稍后去看。
        let (value, hint) = note_notify(
            json!({"ok": true}),
            &Notified::NoAnswer("实例 cat-1 在 5s 内没有回应".into()),
        );
        assert_eq!(value["notified"], "failed");
        assert_eq!(value["notify_error"], "实例 cat-1 在 5s 内没有回应");
        assert!(hint.contains("mod list"), "{hint}");
        assert!(!hint.contains("重启"), "{hint}");
        let (_, hint) = note_notify(json!({}), &Notified::Reloaded);
        assert!(hint.contains("重载"), "{hint}");
    }

    /// 管道那头不回话与回错要走不同的提示：前者重载还排在实例那里，后者才要重启。
    #[test]
    fn a_busy_loop_is_told_apart_from_a_lost_notification() {
        // 命令行这边先等满：TimedOut。
        let err = io::Error::new(io::ErrorKind::TimedOut, "实例 cat-1 在 5s 内没有回应");
        assert!(matches!(classify(Err(err)), Notified::NoAnswer(_)));
        // 实例的管道线程替主循环回的超时：是一句普通的错，靠那句话认。
        let err = io::Error::other(format!("实例报错：{}", crate::runtime::LOOP_NO_ANSWER));
        assert!(matches!(classify(Err(err)), Notified::NoAnswer(_)));
        // 别的错是真没通知到，比如实例正在退出。
        let err = io::Error::other("实例报错：实例正在退出");
        assert!(matches!(classify(Err(err)), Notified::Failed(_)));
        // 管道不在是没在跑。
        let err = io::Error::new(io::ErrorKind::NotFound, "找不到管道");
        assert_eq!(classify(Err(err)), Notified::NotRunning);
    }
}
