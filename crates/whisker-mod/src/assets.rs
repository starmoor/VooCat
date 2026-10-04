//! 素材：mod 读自己目录里的文件。名字只能是文件名，不许带路径，大小有上限。

use std::{io, path::Path};

/// 单个素材的大小上限。
pub const MAX_ASSET_BYTES: u64 = 4 * 1024 * 1024;

/// 读 `dir` 下的一个文件。名字不合规、文件不在、太大都报错，错误里说清是哪一种。
pub fn read(dir: &Path, name: &str) -> io::Result<Vec<u8>> {
    if !is_safe_name(name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("素材名只能是一个文件名，不能带路径：{name}"),
        ));
    }
    let path = dir.join(name);
    // 不跟链接：名字再干净，目录里的条目若是个符号链接，指到哪就读到哪。
    // macOS 上解压 zip 会保留链接，分发的 mod 包里就能藏一个指向主人文档的链接。
    let meta = std::fs::symlink_metadata(&path)
        .map_err(|e| io::Error::new(e.kind(), format!("素材 {name} 读不到：{e}")))?;
    if meta.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("素材 {name} 是个链接，不读"),
        ));
    }
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("素材 {name} 不是一个文件"),
        ));
    }
    if meta.len() > MAX_ASSET_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "素材 {name} 有 {} 字节，超过 {}",
                meta.len(),
                MAX_ASSET_BYTES
            ),
        ));
    }
    crate::manifest::read_bounded_bytes(&path, MAX_ASSET_BYTES)?.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("素材 {name} 超过 {MAX_ASSET_BYTES} 字节"),
        )
    })
}

/// 字母、数字、下划线、连字符与点，不以点开头。`..`、反斜杠、冒号都进不来，
/// 所以拼出来的路径一定还在 mod 目录里。
pub fn is_safe_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 120
        && !name.starts_with('.')
        && !name.ends_with('.')
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

#[cfg(test)]
mod cases {
    use super::*;

    #[test]
    fn only_plain_file_names_are_accepted() {
        for good in ["icon.png", "a_b-1.txt", "X.Y"] {
            assert!(is_safe_name(good), "{good}");
        }
        for bad in [
            "",
            ".",
            "..",
            "../x",
            "a/b",
            "a\\b",
            "C:x",
            ".hidden",
            "a.",
            "a b",
            "x\u{4e2d}",
            &"a".repeat(121),
        ] {
            assert!(!is_safe_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn read_reports_missing_and_oversized() {
        let dir = std::env::temp_dir().join(format!("voocat-mod-asset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            read(&dir, "../x").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            read(&dir, "nope.png").unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        std::fs::write(dir.join("ok.txt"), "hi").unwrap();
        assert_eq!(read(&dir, "ok.txt").unwrap(), b"hi");
        let big = vec![0u8; MAX_ASSET_BYTES as usize + 1];
        std::fs::write(dir.join("big.bin"), &big).unwrap();
        assert_eq!(
            read(&dir, "big.bin").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_inside_the_mod_dir_is_not_followed() {
        let outside =
            std::env::temp_dir().join(format!("voocat-mod-outside-{}", std::process::id()));
        let _ = std::fs::remove_file(&outside);
        std::fs::write(&outside, "secret").unwrap();
        let dir = std::env::temp_dir().join(format!("voocat-mod-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("link.txt")).unwrap();
        let err = read(&dir, "link.txt").unwrap_err();
        assert!(err.to_string().contains("是个链接"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&outside);
    }
}
