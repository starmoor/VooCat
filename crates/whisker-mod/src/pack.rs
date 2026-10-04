//! mod 包：一个 mod 目录打成 zip，或者把 zip 解开成文件。
//! 压缩与校验和交给 flate2，zip 的容器格式自己读写，只认最普通的那种：不加密、不分卷、不用 zip64。
//! 解包时每一条路径都要过检查。压缩包是别人发来的，不能让里面的 `..`、绝对路径或符号链接
//! 把文件写到 mods 目录外面去。

use std::{
    fmt, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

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

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;
const LOCAL_HEADER: usize = 30;
const CENTRAL_HEADER: usize = 46;
const EOCD_LEN: usize = 22;
/// zip 注释最多这么长，找目录尾记录时要跨过它。
const MAX_COMMENT: usize = 65_535;
/// 文件名是 UTF-8。
const FLAG_UTF8: u16 = 0x0800;
const FLAG_ENCRYPTED: u16 = 0x0001;
const METHOD_STORE: u16 = 0;
const METHOD_DEFLATE: u16 = 8;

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

fn zip_u32(n: usize) -> Result<u32> {
    u32::try_from(n)
        .ok()
        .filter(|&v| v < u32::MAX)
        .ok_or_else(|| PackError::Unsafe("压缩包超过标准 zip 上限，不支持 zip64".into()))
}

fn write_archive(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let entry_count = u16::try_from(entries.len())
        .ok()
        .filter(|&n| n < u16::MAX)
        .ok_or_else(|| PackError::Unsafe("压缩包文件数超过标准 zip 上限，不支持 zip64".into()))?;
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, content) in entries {
        let name = name.as_bytes();
        let name_len = u16::try_from(name.len())
            .map_err(|_| PackError::Unsafe("压缩包里的路径名超过标准 zip 上限".into()))?;
        let crc = crc32(content);
        // 小脚本压不小多少，压完反而更大或压缩出错都原样存，避免空 Vec 被误当成更小的压缩结果。
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        let deflated = encoder
            .write_all(content)
            .and_then(|()| encoder.finish())
            .ok();
        let (method, stored): (u16, &[u8]) = match deflated.as_deref() {
            Some(deflate) if deflate.len() < content.len() => (METHOD_DEFLATE, deflate),
            _ => (METHOD_STORE, content),
        };
        let offset = zip_u32(out.len())?;
        let stored_len = zip_u32(stored.len())?;
        let plain_len = zip_u32(content.len())?;
        put32(&mut out, LOCAL_SIG);
        put16(&mut out, 20);
        put16(&mut out, FLAG_UTF8);
        put16(&mut out, method);
        // 时间与日期：1980-01-01 00:00，日期字段里日是 1，所以是 0x21。
        put16(&mut out, 0);
        put16(&mut out, 0x21);
        put32(&mut out, crc);
        put32(&mut out, stored_len);
        put32(&mut out, plain_len);
        put16(&mut out, name_len);
        put16(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(stored);

        put32(&mut central, CENTRAL_SIG);
        put16(&mut central, 20);
        put16(&mut central, 20);
        put16(&mut central, FLAG_UTF8);
        put16(&mut central, method);
        put16(&mut central, 0);
        put16(&mut central, 0x21);
        put32(&mut central, crc);
        put32(&mut central, stored_len);
        put32(&mut central, plain_len);
        put16(&mut central, name_len);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put32(&mut central, 0);
        put32(&mut central, offset);
        central.extend_from_slice(name);
    }
    let central_offset = zip_u32(out.len())?;
    let central_len = zip_u32(central.len())?;
    out.extend_from_slice(&central);
    put32(&mut out, EOCD_SIG);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, entry_count);
    put16(&mut out, entry_count);
    put32(&mut out, central_len);
    put32(&mut out, central_offset);
    put16(&mut out, 0);
    Ok(out)
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(data);
    crc.sum()
}

fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn get16(bytes: &[u8], at: usize) -> Option<u16> {
    let raw = bytes.get(at..at + 2)?;
    Some(u16::from_le_bytes([raw[0], raw[1]]))
}

fn get32(bytes: &[u8], at: usize) -> Option<u32> {
    let raw = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
}

/// 目录里的一条记录。
struct Entry {
    name: String,
    method: u16,
    crc: u32,
    /// 压缩后的大小。
    packed: u32,
    /// 解开后的大小。
    plain: u32,
    /// 这一条的数据在压缩包里的起点。
    data_at: usize,
}

/// 读 zip 的目录。只认单卷、不加密、不用 zip64 的包，存储与 deflate 两种压缩方法。
fn read_entries(bytes: &[u8], limits: PackLimits) -> Result<Vec<Entry>> {
    if bytes.len() < EOCD_LEN {
        return Err(PackError::Archive("文件太短，不是 zip".into()));
    }
    // 目录尾记录在文件末尾，后面最多跟一段注释。从后往前找，注释长度对得上剩余字节数的才算，
    // 免得注释里恰好夹着一段同样的签名。
    let scan_from = bytes.len().saturating_sub(EOCD_LEN + MAX_COMMENT);
    let mut eocd = None;
    for at in (scan_from..=bytes.len() - EOCD_LEN).rev() {
        if get32(bytes, at) == Some(EOCD_SIG)
            && get16(bytes, at + 20)
                .is_some_and(|comment| at + EOCD_LEN + comment as usize == bytes.len())
        {
            eocd = Some(at);
            break;
        }
    }
    let eocd =
        eocd.ok_or_else(|| PackError::Archive("找不到 zip 的目录，不是 zip 或者已经坏了".into()))?;
    let (disk, cd_disk, entries_here, entries_total, cd_size, cd_offset) = (
        get16(bytes, eocd + 4),
        get16(bytes, eocd + 6),
        get16(bytes, eocd + 8),
        get16(bytes, eocd + 10),
        get32(bytes, eocd + 12),
        get32(bytes, eocd + 16),
    );
    let simple = |what: &str| PackError::Archive(format!("只认最普通的 zip，这个{what}"));
    if disk != Some(0) || cd_disk != Some(0) || entries_here != entries_total {
        return Err(simple("分了卷"));
    }
    if entries_total == Some(u16::MAX) || cd_size == Some(u32::MAX) || cd_offset == Some(u32::MAX) {
        return Err(simple("用了 zip64"));
    }
    let (Some(entries), Some(cd_size), Some(cd_offset)) = (entries_total, cd_size, cd_offset)
    else {
        return Err(simple("目录读不出来"));
    };
    if entries as usize > limits.max_files {
        return Err(PackError::Unsafe(format!(
            "压缩包里有 {entries} 个文件，最多 {} 个",
            limits.max_files
        )));
    }
    // 目录必须在目录尾记录前面，且整个落在文件里。偏移是包里写的数，不查就会拿它去切别的地方。
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|end| *end as usize <= eocd)
        .ok_or_else(|| PackError::Archive("目录的位置对不上".into()))?;
    let central = &bytes[cd_offset as usize..cd_end as usize];
    let mut out = Vec::new();
    let mut at = 0usize;
    for _ in 0..entries {
        if at
            .checked_add(CENTRAL_HEADER)
            .is_none_or(|end| end > central.len())
            || get32(central, at) != Some(CENTRAL_SIG)
        {
            return Err(PackError::Archive("目录里的条目读不出来".into()));
        }
        let (flags, method, crc, packed, plain, name_len, extra_len, comment_len, external, local) = (
            get16(central, at + 8),
            get16(central, at + 10),
            get32(central, at + 16),
            get32(central, at + 20),
            get32(central, at + 24),
            get16(central, at + 28),
            get16(central, at + 30),
            get16(central, at + 32),
            get32(central, at + 38),
            get32(central, at + 42),
        );
        let (
            Some(flags),
            Some(method),
            Some(crc),
            Some(packed),
            Some(plain),
            Some(name_len),
            Some(extra_len),
            Some(comment_len),
            Some(external),
            Some(local),
        ) = (
            flags,
            method,
            crc,
            packed,
            plain,
            name_len,
            extra_len,
            comment_len,
            external,
            local,
        )
        else {
            return Err(PackError::Archive("目录里的条目读不出来".into()));
        };
        let bad_entry = || PackError::Archive("目录里的条目读不出来".into());
        let name_at = at + CENTRAL_HEADER;
        let name_end = name_at
            .checked_add(name_len as usize)
            .ok_or_else(bad_entry)?;
        let next = name_end
            .checked_add(extra_len as usize)
            .and_then(|n| n.checked_add(comment_len as usize))
            .filter(|&n| n <= central.len())
            .ok_or_else(bad_entry)?;
        let name = std::str::from_utf8(&central[name_at..name_end])
            .map_err(|_| PackError::Archive("压缩包里的文件名不是 UTF-8".into()))?
            .to_string();
        if flags & FLAG_ENCRYPTED != 0 {
            return Err(simple("是加密的"));
        }
        // 外部属性的高 16 位在 Unix 上是文件模式，0o120000 是符号链接。
        if external >> 16 & 0o170000 == 0o120000 {
            return Err(PackError::Unsafe(format!("符号链接：{name}")));
        }
        if !matches!(method, METHOD_STORE | METHOD_DEFLATE) {
            return Err(PackError::Archive(format!(
                "{name} 用的压缩方法不支持，只认存储与 deflate"
            )));
        }
        if plain as u64 > limits.max_file_bytes {
            return Err(PackError::Unsafe(format!(
                "{name} 解开有 {plain} 字节，单个文件最多 {}",
                limits.max_file_bytes
            )));
        }
        // 数据的起点按本地文件头算，它带的额外字段长度可以与目录里的不一样。
        let bad_header = || PackError::Archive(format!("{name} 的文件头对不上"));
        let local = local as usize;
        let header_end = local
            .checked_add(LOCAL_HEADER)
            .filter(|&end| end <= cd_offset as usize)
            .ok_or_else(bad_header)?;
        if get32(bytes, local) != Some(LOCAL_SIG) {
            return Err(bad_header());
        }
        let (Some(local_name), Some(local_extra)) =
            (get16(bytes, local + 26), get16(bytes, local + 28))
        else {
            return Err(bad_header());
        };
        let data_at = header_end
            .checked_add(local_name as usize)
            .and_then(|n| n.checked_add(local_extra as usize))
            .ok_or_else(bad_header)?;
        // 数据必须整个落在目录前面。偏移与大小都是包里写的数，不查就会拿它去切别的地方。
        data_at
            .checked_add(packed as usize)
            .filter(|end| *end <= cd_offset as usize)
            .ok_or_else(|| PackError::Archive(format!("{name} 的数据跑到目录里去了")))?;
        at = next;
        out.push(Entry {
            name,
            method,
            crc,
            packed,
            plain,
            data_at,
        });
    }
    Ok(out)
}

/// 解开一个条目的数据并核对校验和。
fn unpack_entry(bytes: &[u8], entry: &Entry, limits: PackLimits) -> Result<Vec<u8>> {
    let data = &bytes[entry.data_at..entry.data_at + entry.packed as usize];
    let content = match entry.method {
        METHOD_STORE => {
            if entry.packed != entry.plain {
                return Err(PackError::Archive(format!("{} 的大小对不上", entry.name)));
            }
            data.to_vec()
        }
        _ => {
            let mut out = Vec::new();
            // 多读一个字节就停：声明的大小不可信，解压不能没有上限。
            let cap = limits.max_file_bytes.saturating_add(1);
            flate2::read::DeflateDecoder::new(data)
                .take(cap)
                .read_to_end(&mut out)
                .map_err(|e| PackError::Archive(format!("{} 解不开：{e}", entry.name)))?;
            if out.len() as u64 > limits.max_file_bytes {
                return Err(PackError::Unsafe(format!(
                    "{} 解开超过 {} 字节",
                    entry.name, limits.max_file_bytes
                )));
            }
            out
        }
    };
    if content.len() as u64 != entry.plain as u64 {
        return Err(PackError::Archive(format!(
            "{} 的大小与目录里写的不一样",
            entry.name
        )));
    }
    if crc32(&content) != entry.crc {
        return Err(PackError::Archive(format!(
            "{} 的校验和不对，包坏了",
            entry.name
        )));
    }
    Ok(content)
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
