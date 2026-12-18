//! mod 包路径安全校验、分隔符归一与大小写无关冲突归并。

use std::path::{Path, PathBuf};

use super::{PackError, Result};

/// `path` 相对 `root` 的名字，用 `/` 分隔。只能是一级级的普通目录名，不能爬出去。
pub(super) fn relative_name(root: &Path, path: &Path) -> Result<String> {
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
pub(super) fn check_name(name: &str) -> Result<Option<PathBuf>> {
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
pub(super) fn separators(name: &str) -> String {
    name.replace('\\', "/")
}

/// 路径不分大小写的写法，分隔符统一成 `/`。包里的路径已经过 [`check_name`]，一段里不会有分隔符，
/// 所以前面再加一道 `/` 就能比出谁是谁的下层。
pub(super) fn is_dir_prefix(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .is_some_and(|rest| rest.starts_with('/'))
}

pub(super) fn fold(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}
