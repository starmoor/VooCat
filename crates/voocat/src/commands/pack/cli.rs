//! mod 包导出落盘、运行中实例重载通知以及 `voocat mod import` / `export` 命令行入口。

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};
use whisker_mod::{PackLimits, manifest::is_safe_id, pack};

use crate::cli::Opts;

use super::{install, io_message};

/// 压缩包本身的上限。解开后的上限在 `PackLimits`，包要整个读进内存，先在这里拦住。
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;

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
