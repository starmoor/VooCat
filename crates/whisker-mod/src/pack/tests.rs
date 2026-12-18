//! mod 包的测试：打包与解包来回、别处做的 zip 也认、危险的路径与超限都被拦下，而且拦下时盘上不留东西。

use std::path::{Path, PathBuf};

use super::*;

mod validation;

/// 一次测试用的目录，用完删掉。名字带进程号与序号，并行跑与上次残留都不会撞。
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch(tag: &str) -> Scratch {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "voocat-pack-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

fn write(path: &Path, content: impl AsRef<[u8]>) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

fn deflate(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut out = Vec::new();
    let mut encoder = flate2::write::DeflateEncoder::new(&mut out, flate2::Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap();
    out
}

/// 手工拼一个 zip，模拟别的工具打出来的包：每一条的标记、压缩方法、额外字段、外部属性都能指定。
struct Spec {
    name: String,
    content: Vec<u8>,
    deflate: bool,
    flags: u16,
    external: u32,
    local_extra: Vec<u8>,
    /// 本地文件头里的大小与校验和写零，真值放在数据后面的描述符里。
    descriptor: bool,
}

impl Spec {
    fn new(name: &str, content: impl AsRef<[u8]>) -> Spec {
        Spec {
            name: name.into(),
            content: content.as_ref().to_vec(),
            deflate: false,
            flags: 0,
            external: 0,
            local_extra: Vec::new(),
            descriptor: false,
        }
    }

    fn squeezed(mut self) -> Spec {
        self.deflate = true;
        self
    }

    fn flagged(mut self, flags: u16) -> Spec {
        self.flags |= flags;
        self
    }
}

/// 按 `specs` 拼 zip。`twist` 在收尾前改EOCD 的字段，用来伪造分卷与 zip64。
fn build(specs: &[Spec], comment: &[u8], twist: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for spec in specs {
        let name = spec.name.as_bytes();
        let crc = crc32(&spec.content);
        let (method, data) = if spec.deflate {
            (METHOD_DEFLATE, deflate(&spec.content))
        } else {
            (METHOD_STORE, spec.content.clone())
        };
        let offset = out.len() as u32;
        let (shown_crc, shown_packed, shown_plain) = if spec.descriptor {
            (0, 0, 0)
        } else {
            (crc, data.len() as u32, spec.content.len() as u32)
        };
        put32(&mut out, LOCAL_SIG);
        put16(&mut out, 20);
        put16(&mut out, spec.flags | FLAG_UTF8);
        put16(&mut out, method);
        put16(&mut out, 0);
        put16(&mut out, 0x21);
        put32(&mut out, shown_crc);
        put32(&mut out, shown_packed);
        put32(&mut out, shown_plain);
        put16(&mut out, name.len() as u16);
        put16(&mut out, spec.local_extra.len() as u16);
        out.extend_from_slice(name);
        out.extend_from_slice(&spec.local_extra);
        out.extend_from_slice(&data);
        if spec.descriptor {
            put32(&mut out, 0x0807_4b50);
            put32(&mut out, crc);
            put32(&mut out, data.len() as u32);
            put32(&mut out, spec.content.len() as u32);
        }

        put32(&mut central, CENTRAL_SIG);
        put16(&mut central, 20);
        put16(&mut central, 20);
        put16(&mut central, spec.flags | FLAG_UTF8);
        put16(&mut central, method);
        put16(&mut central, 0);
        put16(&mut central, 0x21);
        put32(&mut central, crc);
        put32(&mut central, data.len() as u32);
        put32(&mut central, spec.content.len() as u32);
        put16(&mut central, name.len() as u16);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put32(&mut central, spec.external);
        put32(&mut central, offset);
        central.extend_from_slice(name);
    }
    let central_offset = out.len() as u32;
    out.extend_from_slice(&central);
    put32(&mut out, EOCD_SIG);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, specs.len() as u16);
    put16(&mut out, specs.len() as u16);
    put32(&mut out, central.len() as u32);
    put32(&mut out, central_offset);
    put16(&mut out, comment.len() as u16);
    out.extend_from_slice(comment);
    twist(&mut out);
    out
}

/// 目录在整份 zip 里的起点，从文件尾的目录尾记录里读。
fn cd_offset(zip: &[u8]) -> usize {
    let eocd = zip.len() - EOCD_LEN;
    u32::from_le_bytes(zip[eocd + 16..eocd + 20].try_into().unwrap()) as usize
}

fn dest_under(root: &Path) -> PathBuf {
    let dest = root.join("out");
    fs::create_dir_all(&dest).unwrap();
    dest
}

fn listed(dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    fn walk(dir: &Path, base: &Path, names: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, base, names);
            } else {
                names.push(
                    path.strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    walk(dir, dir, &mut names);
    names.sort();
    names
}

fn small_limits() -> PackLimits {
    PackLimits {
        max_files: 4,
        max_file_bytes: 10_000,
        max_total_bytes: 15_000,
    }
}

#[test]
fn packing_and_unpacking_round_trip_and_packing_is_deterministic() {
    let fx = scratch("round-trip");
    let dir = fx.0.join("polite-cat");
    write(
        &dir.join("mod.toml"),
        "id = \"polite-cat\"\nname = \"客气猫\"\n",
    );
    write(&dir.join("init.lua"), "voocat.say(\"喵\")\n");
    let blob: Vec<u8> = (0..=255u8).cycle().take(5000).collect();
    write(&dir.join("assets/icons/tail.bin"), &blob);
    write(&dir.join("zz.txt"), "排到最后");
    let first = pack_dir(&dir, PackLimits::default()).unwrap();
    let second = pack_dir(&dir, PackLimits::default()).unwrap();
    assert_eq!(first, second, "同样的内容打出来的包要逐字节相同");

    let dest = dest_under(&fx.0);
    let written = unpack(&first, &dest, PackLimits::default()).unwrap();
    let mut names: Vec<String> = written
        .iter()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["assets/icons/tail.bin", "init.lua", "mod.toml", "zz.txt"]
    );
    assert_eq!(listed(&dest), names);
    assert_eq!(fs::read(dir.join("assets/icons/tail.bin")).unwrap(), blob);
    assert_eq!(fs::read_to_string(dest.join("zz.txt")).unwrap(), "排到最后");
    // 不套文件夹的包，解开来就是 mod 目录。
    assert_eq!(find_mod_dir(&dest).unwrap(), dest);
    // 空目录不进包，解开来也没有它。
    fs::create_dir_all(dir.join("empty")).unwrap();
    let again = pack_dir(&dir, PackLimits::default()).unwrap();
    assert_eq!(first.len(), again.len());
}

#[test]
fn zips_made_by_other_tools_are_read() {
    let fx = scratch("foreign");
    let big: Vec<u8> = (0..20_000u32).map(|i| (i % 251) as u8).collect();
    let mut extra = Vec::new();
    put16(&mut extra, 0x5455);
    put16(&mut extra, 4);
    put16(&mut extra, 0);
    put16(&mut extra, 0);
    let specs = vec![
        Spec::new("polite-cat/", []),
        // 本地文件头带额外字段，长度与目录里的不一样。
        Spec {
            local_extra: extra,
            ..Spec::new("polite-cat/mod.toml", "id = \"polite-cat\"\n")
        },
        // 数据后面跟描述符，本地文件头里的大小写零。
        Spec::new("polite-cat/init.lua", "voocat.say(\"你好\")\n")
            .squeezed()
            .flagged(0x0008),
        Spec::new("polite-cat/assets/blob.bin", &big).squeezed(),
    ];
    // 注释里夹着一段目录尾记录的签名，不该被认成目录的尾。
    let mut comment = vec![0x50, 0x4b, 0x05, 0x06];
    comment.extend("这一段只是注释".repeat(40).as_bytes());
    let zip = build(&specs, &comment, |_| {});
    let dest = dest_under(&fx.0);
    let written = unpack(&zip, &dest, PackLimits::default()).unwrap();
    assert_eq!(written.len(), 3, "{written:?}");
    assert_eq!(
        fs::read(dest.join("polite-cat/assets/blob.bin")).unwrap(),
        big
    );
    assert_eq!(
        fs::read_to_string(dest.join("polite-cat/init.lua")).unwrap(),
        "voocat.say(\"你好\")\n"
    );
    // 外面套了一层文件夹也认得出来。
    assert_eq!(find_mod_dir(&dest).unwrap(), dest.join("polite-cat"));
}

#[test]
fn unsafe_paths_are_refused_and_nothing_is_written() {
    let fx = scratch("unsafe");
    for (index, name) in [
        "../x.lua",
        "a/../../x.lua",
        "/abs/x.lua",
        "C:/x.lua",
        "C:\\x.lua",
        // 反斜杠当成目录分隔符之后，往上爬、绝对路径、设备名、冒号一个都过不去。
        "..\\x.lua",
        "a\\..\\..\\x.lua",
        "\\abs\\x.lua",
        "a\\file.txt:hidden",
        "NUL\\x.lua",
        "a\\nul.txt",
        "a\\trailing.\\x",
        "file.txt:hidden",
        "NUL",
        "nul.txt",
        "con.lua",
        "COM1",
        "LPT9.bin",
        "trailing.",
        "trailing ",
        "a\u{1}b.lua",
        "//",
        "",
    ]
    .into_iter()
    .enumerate()
    {
        let zip = build(&[Spec::new(name, "x")], &[], |_| {});
        let dest = fx.0.join(format!("dest-{index}"));
        fs::create_dir_all(&dest).unwrap();
        let error = unpack(&zip, &dest, PackLimits::default())
            .err()
            .unwrap_or_else(|| panic!("{name:?} 该被拦下"));
        assert!(matches!(error, PackError::Unsafe(_)), "{name:?}: {error:?}");
        assert!(listed(&dest).is_empty(), "{name:?} 拦下了却写了文件");
    }
}

#[test]
fn backslash_separators_from_windows_powershell_are_read() {
    let fx = scratch("backslash");
    let dest = dest_under(&fx.0);
    // Windows PowerShell 5.1 的 Compress-Archive 打出来的样子，真机上抓下来的条目名：
    // 外面套一层文件夹，路径用反斜杠，文件夹自己也占一条。
    let zip = build(
        &[
            Spec::new("download-main\\", []),
            Spec::new("download-main\\mod.toml", "id = \"zipcat\"\n"),
            Spec::new("download-main\\init.lua", "voocat.say(\"hi\")\n"),
            Spec::new("__MACOSX\\download-main\\junk", "x"),
        ],
        &[],
        |_| {},
    );
    let written = unpack(&zip, &dest, PackLimits::default()).unwrap();
    assert_eq!(
        listed(&dest),
        [
            "__MACOSX/download-main/junk",
            "download-main/init.lua",
            "download-main/mod.toml"
        ]
    );
    assert_eq!(written.len(), 3, "{written:?}");
    assert_eq!(find_mod_dir(&dest).unwrap(), dest.join("download-main"));
    // 归一之后撞成同一条路径的，按重复拒收，不留东西。
    let twice = build(
        &[Spec::new("a\\b.lua", "1"), Spec::new("a/b.lua", "2")],
        &[],
        |_| {},
    );
    let fresh = fx.0.join("twice");
    fs::create_dir_all(&fresh).unwrap();
    let error = unpack(&twice, &fresh, PackLimits::default()).unwrap_err();
    assert!(error.to_string().contains("两遍"), "{error}");
    assert!(listed(&fresh).is_empty());
}

#[test]
#[cfg(unix)]
fn packing_refuses_a_backslash_in_a_file_name() {
    // 这种文件名只有 Unix 上建得出来。照原样放进包里，对方解开后它成了一个目录，所以打包时拒。
    let fx = scratch("pack-backslash");
    let dir = fx.0.join("mod");
    write(&dir.join("mod.toml"), "id = \"a\"\n");
    write(&dir.join("weird\\name.lua"), "x");
    let error = pack_dir(&dir, PackLimits::default()).unwrap_err();
    assert!(error.to_string().contains("反斜杠"), "{error}");
    assert!(check_name("a\\b.lua").is_err());
}

#[test]
fn links_encryption_split_volumes_and_zip64_are_refused() {
    let fx = scratch("odd");
    let dest = dest_under(&fx.0);
    // Unix 模式位里的符号链接。
    let link = Spec {
        external: 0o120777 << 16,
        ..Spec::new("init.lua", "../../etc/passwd")
    };
    let zip = build(&[link], &[], |_| {});
    assert!(matches!(
        unpack(&zip, &dest, PackLimits::default()),
        Err(PackError::Unsafe(_))
    ));
    // 加密的。
    let zip = build(
        &[Spec::new("init.lua", "x").flagged(FLAG_ENCRYPTED)],
        &[],
        |_| {},
    );
    assert!(matches!(
        unpack(&zip, &dest, PackLimits::default()),
        Err(PackError::Archive(_))
    ));
    // 分卷：盘号不是零。目录尾记录的第 5 个字节起是盘号。
    let zip = build(&[Spec::new("init.lua", "x")], &[], |out| {
        let at = out.len() - EOCD_LEN + 4;
        out[at] = 1;
    });
    assert!(
        unpack(&zip, &dest, PackLimits::default())
            .unwrap_err()
            .to_string()
            .contains("分了卷")
    );
    // zip64：目录偏移与条目数都是全一。
    let zip = build(&[Spec::new("init.lua", "x")], &[], |out| {
        let at = out.len() - 6;
        out[at..at + 4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    });
    assert!(
        unpack(&zip, &dest, PackLimits::default())
            .unwrap_err()
            .to_string()
            .contains("zip64")
    );
    assert!(listed(&dest).is_empty());
}

fn build_raw_entry(raw_name: &[u8], flags: u16, central_extra: &[u8], content: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let crc = crc32(content);
    let len = content.len() as u32;
    put32(&mut out, LOCAL_SIG);
    put16(&mut out, 20);
    put16(&mut out, flags);
    put16(&mut out, METHOD_STORE);
    put16(&mut out, 0);
    put16(&mut out, 0x21);
    put32(&mut out, crc);
    put32(&mut out, len);
    put32(&mut out, len);
    put16(&mut out, raw_name.len() as u16);
    put16(&mut out, 0);
    out.extend_from_slice(raw_name);
    out.extend_from_slice(content);

    let central_offset = out.len() as u32;
    let mut central = Vec::new();
    put32(&mut central, CENTRAL_SIG);
    put16(&mut central, 20);
    put16(&mut central, 20);
    put16(&mut central, flags);
    put16(&mut central, METHOD_STORE);
    put16(&mut central, 0);
    put16(&mut central, 0x21);
    put32(&mut central, crc);
    put32(&mut central, len);
    put32(&mut central, len);
    put16(&mut central, raw_name.len() as u16);
    put16(&mut central, central_extra.len() as u16);
    put16(&mut central, 0);
    put16(&mut central, 0);
    put16(&mut central, 0);
    put32(&mut central, 0);
    put32(&mut central, 0);
    central.extend_from_slice(raw_name);
    central.extend_from_slice(central_extra);

    out.extend_from_slice(&central);
    put32(&mut out, EOCD_SIG);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, 1);
    put16(&mut out, 1);
    put32(&mut out, central.len() as u32);
    put32(&mut out, central_offset);
    put16(&mut out, 0);
    out
}

fn unicode_path_extra(version: u8, name_crc: u32, payload: &[u8]) -> Vec<u8> {
    let mut extra = Vec::new();
    put16(&mut extra, 0x7075);
    put16(&mut extra, (5 + payload.len()) as u16);
    extra.push(version);
    put32(&mut extra, name_crc);
    extra.extend_from_slice(payload);
    extra
}

#[test]
fn unicode_path_extra_0x7075_decodes_and_enforces_checks() {
    // GBK 编码的 `中文/说明.txt`（非合法 UTF-8，且未置 FLAG_UTF8）。
    let gbk_name = b"\xd6\xd0\xce\xc4/\xcb\xb5\xc3\xf7.txt";
    let gbk_crc = crc32(gbk_name);

    // 1. 前置无关扩展字段 0x5455 + 有效 0x7075 含中文路径正常解包。
    let fx = scratch("u7075-ok");
    let dest = dest_under(&fx.0);
    let mut extra = Vec::new();
    put16(&mut extra, 0x5455);
    put16(&mut extra, 2);
    extra.extend_from_slice(&[0x01, 0x02]);
    extra.extend_from_slice(&unicode_path_extra(1, gbk_crc, "中文/说明.txt".as_bytes()));
    let zip = build_raw_entry(gbk_name, 0, &extra, "喵呜".as_bytes());
    let written = unpack(&zip, &dest, PackLimits::default()).unwrap();
    assert_eq!(written.len(), 1);
    assert_eq!(
        fs::read_to_string(dest.join("中文").join("说明.txt")).unwrap(),
        "喵呜"
    );

    let bad_fx = scratch("u7075-bad");
    let bad_dest = dest_under(&bad_fx.0);
    let assert_utf8_archive_err = |bytes: &[u8], case: &str| {
        let err = unpack(bytes, &bad_dest, PackLimits::default()).unwrap_err();
        assert!(matches!(err, PackError::Archive(_)), "{case}: {err}");
        let msg = err.to_string();
        assert!(
            msg.contains("UTF-8") && msg.contains("voocat mod export"),
            "{case}: {msg}"
        );
    };

    // 2. CRC 不匹配被拒。
    let bad_crc = unicode_path_extra(1, gbk_crc ^ 1, "中文/说明.txt".as_bytes());
    assert_utf8_archive_err(&build_raw_entry(gbk_name, 0, &bad_crc, b"x"), "bad crc");

    // 3. version != 1 被拒。
    let bad_ver = unicode_path_extra(2, gbk_crc, "中文/说明.txt".as_bytes());
    assert_utf8_archive_err(&build_raw_entry(gbk_name, 0, &bad_ver, b"x"), "bad version");

    // 4. 0x7075 内含非法 UTF-8 被拒。
    let bad_utf8 = unicode_path_extra(1, gbk_crc, &[0xFF, 0xFE, 0xFD]);
    assert_utf8_archive_err(&build_raw_entry(gbk_name, 0, &bad_utf8, b"x"), "bad utf8");

    // 5. 纯 GBK 无 0x7075 返回含指引的报错；短于 5 字节的 0x7075 同样被拒。
    assert_utf8_archive_err(&build_raw_entry(gbk_name, 0, &[], b"x"), "plain gbk");
    let mut short_extra = Vec::new();
    put16(&mut short_extra, 0x7075);
    put16(&mut short_extra, 4);
    short_extra.extend_from_slice(&[1, 0, 0, 0]);
    assert_utf8_archive_err(
        &build_raw_entry(gbk_name, 0, &short_extra, b"x"),
        "short extra",
    );

    // 6. 0x7075 内含 `../escape` 与控制字符仍被路径安全门禁拦截。
    let traversal = unicode_path_extra(1, gbk_crc, b"../escape.txt");
    let err = unpack(
        &build_raw_entry(gbk_name, 0, &traversal, b"x"),
        &bad_dest,
        PackLimits::default(),
    )
    .unwrap_err();
    assert!(matches!(err, PackError::Unsafe(_)), "traversal: {err}");

    let ctrl = unicode_path_extra(1, gbk_crc, b"ok/\x07bad.txt");
    let err = unpack(
        &build_raw_entry(gbk_name, 0, &ctrl, b"x"),
        &bad_dest,
        PackLimits::default(),
    )
    .unwrap_err();
    assert!(matches!(err, PackError::Unsafe(_)), "control char: {err}");
    assert!(listed(&bad_dest).is_empty());
}
