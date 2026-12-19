//! mod 清单与脚本受限读取：拒绝符号链接、非普通文件与超限内容。

use std::{io, path::Path};

/// `mod.toml` 的大小上限。清单里最长的是 40 个字的 name，几 KB 都用不到；
/// 不设上限的话，目录里误放一个几个 GB 的同名文件，整份读进内存才发现不是清单。
pub const MAX_MANIFEST_BYTES: u64 = 64 * 1024;

/// 读清单、入口脚本这类小文本，上限 `max_bytes`。不跟链接、只认普通文件、先看大小再读，
/// 与素材同一条规矩：名字再干净，目录里的条目也可能是指到别处的链接，macOS 上解压 zip 会保留它们；
/// 管道这类东西当文件去读会一直等下去，装 mod 的那一步从此不回来。
/// `missing` 接在“不存在”后面，说清缺了它意味着什么。
pub(crate) fn read_small_text(
    path: &Path,
    max_bytes: u64,
    missing: &str,
) -> Result<String, String> {
    let shown = path.display();
    let meta = std::fs::symlink_metadata(path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            format!("{shown} 不存在{missing}")
        } else {
            format!("{shown} 读不出来：{e}")
        }
    })?;
    if meta.file_type().is_symlink() {
        return Err(format!("{shown} 是个链接，不读"));
    }
    if !meta.is_file() {
        return Err(format!("{shown} 不是一个文件"));
    }
    if meta.len() > max_bytes {
        return Err(format!("{shown} 有 {} 字节，超过 {max_bytes}", meta.len()));
    }
    let bytes = read_bounded_bytes(path, max_bytes)
        .map_err(|e| format!("{shown} 读不出来：{e}"))?
        .ok_or_else(|| format!("{shown} 超过 {max_bytes} 字节"))?;
    String::from_utf8(bytes).map_err(|e| format!("{shown} 不是 UTF-8：{e}"))
}

/// 最多读 `max_bytes` 字节；文件在打开后继续长大超过上限时返回 `Ok(None)`，避免无界分配。
pub(crate) fn read_bounded_bytes(path: &Path, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        Ok(None)
    } else {
        Ok(Some(bytes))
    }
}
