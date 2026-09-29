//! mod 包的导入与导出：把别人发来的 zip 装进 mods 目录，把装着的 mod 打成 zip 发给别人。
//! 解包与路径检查在 `whisker_mod::pack`。这里管的是落位、换掉旧版、装完当场验一遍、通知实例重载。

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};
use whisker_mod::{PackLimits, manifest::is_safe_id, pack};

use crate::cli::Opts;

/// 压缩包本身的上限。解开后的上限在 `PackLimits`，包要整个读进内存，先在这里拦住。
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
/// 导入时的暂存目录与换下来的旧版，名字都以这个开头，装载 mod 时跳过。
const STAGING_PREFIX: &str = ".staging-";
const REPLACED_PREFIX: &str = ".replaced-";

/// 装进去之后的样子，给命令行回报用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub version: String,
    pub dir: PathBuf,
}

/// 暂存目录，离开作用域时连同里面的东西一起删掉，导入中途出错也不留半个目录。
struct Staging(PathBuf);

impl Staging {
    fn new(path: PathBuf) -> io::Result<Staging> {
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path)?;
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
        let _ = fs::remove_dir_all(&trash);
        fs::rename(&target, &trash).map_err(|e| io_message("旧版挪不开", e))?;
        Some(trash)
    } else {
        None
    };
    if let Err(e) = fs::rename(&found, &target) {
        if let Some(trash) = &old {
            let _ = fs::rename(trash, &target);
        }
        return Err(io_message("放不进 mods 目录", e));
    }
    match whisker_mod::ModHost::check(&target) {
        Ok(_) => {
            if let Some(trash) = &old {
                let _ = fs::remove_dir_all(trash);
            }
        }
        Err(message) => {
            // 撤回：新的挪回暂存目录，随它一起删掉；旧的放回原处。
            let _ = fs::rename(&target, staging.0.join("rejected"));
            if let Some(trash) = &old {
                let _ = fs::rename(trash, &target);
            }
            return Err(format!("{} 装不上，已经撤回：{message}", manifest.id));
        }
    }
    Ok(Installed {
        id: manifest.id,
        name: manifest.name,
        version: manifest.version,
        dir: target,
    })
}

/// 上次导入同一个 id 时被打断，旧版还留在换下来的目录里。把它放回 `target`。
/// 旧版已经在了，换下来的那份就是多余的，删掉。
fn put_back_interrupted(mods_dir: &Path, id: &str, target: &Path) -> Result<(), String> {
    let prefix = format!("{REPLACED_PREFIX}{id}-");
    let entries = match fs::read_dir(mods_dir) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_leftover = path.is_dir()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(&prefix));
        if !is_leftover {
            continue;
        }
        if target.exists() {
            let _ = fs::remove_dir_all(&path);
        } else if let Err(e) = fs::rename(&path, target) {
            return Err(io_message("换下来的旧版放不回去", e));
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
    Failed(String),
}

pub(crate) fn notify_running(opts: &Opts) -> Notified {
    // 实例用 `--id` 选，与 status、stop、mod list 那一套同名。提醒的子命令里 `--id` 另有所指，才叫 `--instance`。
    let instance = opts.get("id").unwrap_or("cat-1");
    match crate::commands::control::call_id(instance, json!({"cmd": "mod-reload"})) {
        Ok(_) => Notified::Reloaded,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Notified::NotRunning,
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
    let value = json!({
        "ok": true,
        "id": installed.id,
        "name": installed.name,
        "version": installed.version,
        "dir": whisker_core::paths::display_path(&installed.dir),
    });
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
        let src = root.join("src");
        write(
            &src.join("download-main/mod.toml"),
            "id = \"night-owl\"\nname = \"夜猫子\"\nversion = \"0.2.0\"\npermissions = [\"speak\"]\n",
        );
        write(&src.join("download-main/init.lua"), init);
        write(&src.join("readme.txt"), extra);
        pack::pack_dir(&src, PackLimits::default()).unwrap()
    }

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
        let zip = wrapped_zip(&root, "voocat.on(\"signal\", function() end)", "v2");
        install(&mods, &zip, false).unwrap_err();
        // 旧版回到了原位，所以这次不加 --force 装不上；它还在。
        assert!(mods.join("night-owl/mod.toml").is_file());
        assert!(!mods.join(".replaced-night-owl-999").exists());
        // 加上 --force 才换掉。
        install(&mods, &zip, true).unwrap();
        assert!(
            fs::read_to_string(mods.join("night-owl/init.lua"))
                .unwrap()
                .contains("voocat.on")
        );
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
        let (value, hint) = note_notify(json!({"ok": true}), &Notified::Failed("超时".into()));
        assert_eq!(value["notified"], "failed");
        assert_eq!(value["notify_error"], "超时");
        assert!(hint.contains("重启实例"), "{hint}");
        let (_, hint) = note_notify(json!({}), &Notified::Reloaded);
        assert!(hint.contains("重载"), "{hint}");
    }
}
