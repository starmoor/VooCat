//! mod 包：一个 mod 目录打成 zip，或者把 zip 解开成文件。
//! 压缩与校验和交给 flate2，zip 的容器格式自己读写，只认最普通的那种：不加密、不分卷、不用 zip64。
//! 解包时每一条路径都要过检查。压缩包是别人发来的，不能让里面的 `..`、绝对路径或符号链接
//! 把文件写到 mods 目录外面去。
//! 子模块导航：单卷 zip 容器读写与 CRC32 校验 `zip`。

use std::{
    fmt, fs,
    io::Write,
    path::{Path, PathBuf},
};

mod zip;
#[cfg(test)]
use zip::{
    CENTRAL_SIG, EOCD_LEN, EOCD_SIG, FLAG_ENCRYPTED, FLAG_UTF8, LOCAL_HEADER, LOCAL_SIG,
    METHOD_DEFLATE, METHOD_STORE, crc32, put16, put32,
};
use zip::{read_entries, unpack_entry, write_archive};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackLimits {
    /// 压缩包里最多几个文件。
    pub max_files: usize,
    /// 解开后单个文件最多多大，字节。
    pub max_file_bytes: u64,
    /// 解开后所有文件加起来最多多大，字节。
    pub max_total_bytes: u64,
}

impl Default for PackLimits {
    fn default() -> Self {
        // mod 是几十 KB 的脚本加一点素材。一个 mod 带几十 MB 的东西，多半是放错了文件。
        PackLimits {
            max_files: 200,
            max_file_bytes: 4 * 1024 * 1024,
            max_total_bytes: 16 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackError {
    /// 压缩包本身有问题：不是 zip、格式不认、数据对不上。
    Archive(String),
    /// 压缩包里的东西不能照原样放到盘上，或者超出了上限。
    Unsafe(String),
    /// 读写盘出错。
    Io(String),
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PackError::Archive(message) => write!(f, "压缩包有问题：{message}"),
            PackError::Unsafe(message) => write!(f, "不敢解开：{message}"),
            PackError::Io(message) => write!(f, "读写文件出错：{message}"),
        }
    }
}

impl std::error::Error for PackError {}

type Result<T> = std::result::Result<T, PackError>;

fn io_error(e: std::io::Error, what: &impl fmt::Display) -> PackError {
    PackError::Io(format!("{what}：{e}"))
}

/// 把 `dir` 打成一个 zip。子目录递归进去，文件按路径排序，时间一律写 1980-01-01 00:00，
/// 同样的内容打出来的包逐字节相同。
/// 目录里有符号链接就不打包：跟进去会把目录外面的文件也带出来。
pub fn pack_dir(dir: &Path, limits: PackLimits) -> Result<Vec<u8>> {
    let mut files = Vec::new();
    collect_files(dir, &mut files)?;
    if files.len() > limits.max_files {
        return Err(PackError::Unsafe(format!(
            "{} 里有 {} 个文件，最多打包 {} 个",
            dir.display(),
            files.len(),
            limits.max_files
        )));
    }
    let mut total = 0u64;
    let mut entries = Vec::new();
    for (path, size) in files {
        let name = relative_name(dir, &path)?;
        // 先看大小再读。整份读进内存才报超限的话，mod 目录里误放一个几个 GB 的文件就能把命令行撑爆。
        if size > limits.max_file_bytes {
            return Err(oversized(&name, size, limits.max_file_bytes));
        }
        // 读的这一会儿文件还可能长大，按上限多读一字节即停。
        let content = crate::manifest::read_bounded_bytes(&path, limits.max_file_bytes)
            .map_err(|e| io_error(e, &path.display()))?
            .ok_or_else(|| {
                oversized(
                    &name,
                    limits.max_file_bytes.saturating_add(1),
                    limits.max_file_bytes,
                )
            })?;
        total = total.saturating_add(content.len() as u64);
        if total > limits.max_total_bytes {
            return Err(PackError::Unsafe(format!(
                "所有文件加起来超过 {} 字节",
                limits.max_total_bytes
            )));
        }
        entries.push((name, content));
    }
    write_archive(&entries)
}

fn oversized(name: &str, size: u64, max: u64) -> PackError {
    PackError::Unsafe(format!("{name} 有 {size} 字节，单个文件最多 {max}"))
}

/// 递归收集 `dir` 下的普通文件，按路径排序，连大小一起带出来，打包时不用再查一遍。
/// 遇到符号链接或者别的非常规文件都报错：跟进去会把目录外面的文件也带出来。
fn collect_files(dir: &Path, out: &mut Vec<(PathBuf, u64)>) -> Result<()> {
    let mut children: Vec<_> = fs::read_dir(dir)
        .map_err(|e| io_error(e, &dir.display()))?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| io_error(e, &dir.display()))?;
    children.sort_by_key(|entry| entry.file_name());
    for child in children {
        let path = child.path();
        // 不跟符号链接：`metadata` 查的是链接指向的东西，`symlink_metadata` 查的才是它自己。
        let meta = fs::symlink_metadata(&path).map_err(|e| io_error(e, &path.display()))?;
        if meta.file_type().is_symlink() {
            return Err(PackError::Unsafe(format!(
                "{} 是符号链接，不打包",
                path.display()
            )));
        }
        if meta.is_dir() {
            collect_files(&path, out)?;
        } else if meta.is_file() {
            out.push((path, meta.len()));
        } else {
            return Err(PackError::Unsafe(format!(
                "{} 不是普通文件，不打包",
                path.display()
            )));
        }
    }
    Ok(())
}

/// `path` 相对 `root` 的名字，用 `/` 分隔。只能是一级级的普通目录名，不能爬出去。
fn relative_name(root: &Path, path: &Path) -> Result<String> {
    let rel = path
        .strip_prefix(root)
        .map_err(|_| PackError::Unsafe(format!("{} 不在 {} 里", path.display(), root.display())))?;
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            std::path::Component::Normal(part) => parts.push(part.to_str().ok_or_else(|| {
                PackError::Unsafe(format!("{} 的名字不是 UTF-8", path.display()))
            })?),
            _ => {
                return Err(PackError::Unsafe(format!(
                    "{} 的路径里有不能放进压缩包的部分",
                    path.display()
                )));
            }
        }
    }
    let name = parts.join("/");
    check_name(&name)?;
    Ok(name)
}

/// 压缩包里的一条路径能不能照原样放到盘上。返回它相对解包目录的路径，`None` 表示这一条是目录本身。
///
/// 拦下的有：反斜杠、绝对路径、`..`、盘符与 NTFS 的备用数据流写法 `名:流`、Windows 的设备名、
/// 控制字符、结尾的点或空格。Windows 会悄悄改写或者吞掉后几种，解出来的就不是包里写的那份。
///
/// 反斜杠在这里是不放行的。解包先经 [`separators`] 把它归成斜杠再来，打包那边照拒。
fn check_name(name: &str) -> Result<Option<PathBuf>> {
    if name.is_empty() {
        return Err(PackError::Unsafe("压缩包里有一条空路径".into()));
    }
    if name.contains('\\') {
        return Err(PackError::Unsafe(format!("路径里用了反斜杠：{name}")));
    }
    if name.starts_with('/') {
        return Err(PackError::Unsafe(format!("绝对路径：{name}")));
    }
    if name.chars().any(char::is_control) {
        return Err(PackError::Unsafe(format!("路径里有控制字符：{name:?}")));
    }
    // 结尾带斜杠的是目录，目录在写文件时顺手建，不用单独放一条。
    let is_dir = name.ends_with('/');
    let mut path = PathBuf::new();
    for part in name.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(PackError::Unsafe(format!("路径要往上爬：{name}")));
        }
        if part.contains(':') {
            return Err(PackError::Unsafe(format!("路径里有冒号：{name}")));
        }
        if part.ends_with('.') || part.ends_with(' ') {
            return Err(PackError::Unsafe(format!(
                "路径的一段以点或空格结尾，Windows 会把它吃掉：{name}"
            )));
        }
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        ) {
            return Err(PackError::Unsafe(format!(
                "路径的一段是 Windows 的设备名：{name}"
            )));
        }
        path.push(part);
    }
    if path.as_os_str().is_empty() {
        // 只有一串斜杠的条目不是目录，是空路径。
        return Err(PackError::Unsafe("压缩包里有一条空路径".into()));
    }
    Ok(if is_dir { None } else { Some(path) })
}

/// 条目名里的反斜杠当成目录分隔符。
///
/// Windows PowerShell 5.1 的 `Compress-Archive` 在条目名里写的就是反斜杠，pwsh 7 与别的工具写斜杠。
/// Windows 上每台机器默认的 `powershell.exe` 都是 5.1，这种包不认的话，最常见的打包办法打出来的包装不进。
/// 归成斜杠之后再过 [`check_name`]，往上爬、盘符、设备名照样拦得住。
/// 打包那一侧不放宽：盘上名字里真带反斜杠的文件，照原样放进包里，对方解开来就变成了一个目录。
fn separators(name: &str) -> String {
    name.replace('\\', "/")
}

/// 把 zip 解开到 `dest`，返回写出来的文件，路径相对 `dest`。
/// `dest` 要已经存在。已有的文件不覆盖，遇到就报错，所以调用方给一个空目录最稳。
pub fn unpack(bytes: &[u8], dest: &Path, limits: PackLimits) -> Result<Vec<PathBuf>> {
    let entries = read_entries(bytes, limits)?;
    // 先把每一条都解开、核对完再碰盘。写到一半才发现包坏了，会留下半个目录。
    let mut files = Vec::new();
    // 与 `files` 一一对应：不分大小写的路径、包里原来的条目名，查重与查冲突用。
    let mut keys: Vec<String> = Vec::new();
    let mut names: Vec<&str> = Vec::new();
    let mut total = 0u64;
    for entry in &entries {
        let Some(path) = check_name(&separators(&entry.name))? else {
            continue;
        };
        let content = unpack_entry(bytes, entry, limits)?;
        total = total.saturating_add(content.len() as u64);
        if total > limits.max_total_bytes {
            return Err(PackError::Unsafe(format!(
                "所有文件解开后超过 {} 字节",
                limits.max_total_bytes
            )));
        }
        // Windows 的文件名不分大小写，`Mod.toml` 与 `mod.toml` 在那里是同一个文件。按不分大小写来查。
        let key = fold(&path);
        let clash = keys.iter().position(|other| {
            key == *other || is_dir_prefix(&key, other) || is_dir_prefix(other, &key)
        });
        if let Some(at) = clash {
            return Err(if keys[at] == key {
                PackError::Archive(format!("{} 在压缩包里出现了两遍", entry.name))
            } else {
                // `a` 与 `a/b` 同时在包里。落到盘上才报的话，前一条已经写了，建后一条的目录时才失败，
                // 留下半个目录，报的还是一句建不出目录。
                PackError::Archive(format!(
                    "{} 与 {} 既是文件又是文件夹",
                    entry.name, names[at]
                ))
            });
        }
        files.push((path, content));
        keys.push(key);
        names.push(entry.name.as_str());
    }
    let mut written = Vec::new();
    for (path, content) in files {
        let target = dest.join(&path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| io_error(e, &parent.display()))?;
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| io_error(e, &target.display()))?;
        file.write_all(&content)
            .map_err(|e| io_error(e, &target.display()))?;
        written.push(path);
    }
    Ok(written)
}

/// 路径不分大小写的写法，分隔符统一成 `/`。包里的路径已经过 [`check_name`]，一段里不会有分隔符，
/// 所以前面再加一道 `/` 就能比出谁是谁的下层。
fn is_dir_prefix(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|rest| rest.starts_with('/'))
}

fn fold(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

/// 解开之后找出 mod 目录。压缩包里可以是一个 mod 目录本身，也可以是外面再套一层文件夹，
/// 从 GitHub 下载下来就是后一种，旁边还可能跟着 `__MACOSX`、说明文件这类零碎。
/// 所以只认带 `mod.toml` 的那一层：根上有就是根；根上没有，就找直接装着 `mod.toml` 的一级文件夹，只能有一个。
pub fn find_mod_dir(unpacked: &Path) -> Result<PathBuf> {
    if unpacked.join("mod.toml").is_file() {
        return Ok(unpacked.to_path_buf());
    }
    let mut found: Vec<PathBuf> = fs::read_dir(unpacked)
        .map_err(|e| io_error(e, &unpacked.display()))?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| io_error(e, &unpacked.display()))?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && path.join("mod.toml").is_file())
        .collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(PackError::Archive(
            "压缩包里找不到 mod.toml，不是一个 mod".into(),
        )),
        more => Err(PackError::Archive(format!(
            "压缩包里有 {more} 个文件夹带着 mod.toml，说不清是哪个"
        ))),
    }
}
