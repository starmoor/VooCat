//! mod 包的测试：打包与解包来回、别处做的 zip 也认、危险的路径与超限都被拦下，而且拦下时盘上不留东西。

use std::path::{Path, PathBuf};

use super::*;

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

#[test]
fn counts_and_sizes_are_capped_before_anything_is_written() {
    let fx = scratch("caps");
    let dest = dest_under(&fx.0);
    let limits = small_limits();
    let many: Vec<Spec> = (0..5)
        .map(|i| Spec::new(&format!("f{i}.lua"), "x"))
        .collect();
    let zip = build(&many, &[], |_| {});
    assert!(
        unpack(&zip, &dest, limits)
            .unwrap_err()
            .to_string()
            .contains("5 个文件")
    );
    // 目录里写的大小就超了。
    let zip = build(&[Spec::new("big.lua", vec![b'x'; 10_001])], &[], |_| {});
    assert!(
        unpack(&zip, &dest, limits)
            .unwrap_err()
            .to_string()
            .contains("单个文件")
    );
    // 一大串零压得很小，声明的大小不大，解开才发现超了。
    let zip = build(
        &[Spec::new("bomb.lua", vec![0u8; 200_000]).squeezed()],
        &[],
        |out| {
            // 把目录里的声明改成没超：解压的上限要靠读的时候自己拦。
            let cd = cd_offset(out);
            out[cd + 24..cd + 28].copy_from_slice(&5_000u32.to_le_bytes());
        },
    );
    assert!(
        unpack(&zip, &dest, limits)
            .unwrap_err()
            .to_string()
            .contains("超过"),
    );
    // 单个都不超，加起来超了。
    let specs = vec![
        Spec::new("a.lua", vec![b'a'; 8_000]),
        Spec::new("b.lua", vec![b'b'; 8_000]),
    ];
    let zip = build(&specs, &[], |_| {});
    assert!(
        unpack(&zip, &dest, limits)
            .unwrap_err()
            .to_string()
            .contains("所有文件")
    );
    assert!(listed(&dest).is_empty(), "拦下了却写了文件");
}

#[test]
fn a_broken_archive_leaves_nothing_behind() {
    let fx = scratch("broken");
    let dest = dest_under(&fx.0);
    let limits = PackLimits::default();
    let not_zip = b"PK\x03\x04 surely not a zip".to_vec();
    assert!(unpack(&not_zip, &dest, limits).is_err());
    assert!(unpack(b"", &dest, limits).is_err());
    // 校验和不对。
    let mut corrupt = build(&[Spec::new("init.lua", "voocat.say(1)")], &[], |_| {});
    let start = LOCAL_HEADER + "init.lua".len();
    corrupt[start] ^= 0xff;
    let error = unpack(&corrupt, &dest, limits).unwrap_err();
    assert!(error.to_string().contains("校验和"), "{error}");
    // 存储的条目，目录里压缩前后的大小不一致。
    let lying = build(&[Spec::new("init.lua", "abc")], &[], |out| {
        let cd = cd_offset(out);
        out[cd + 20..cd + 24].copy_from_slice(&2u32.to_le_bytes());
    });
    assert!(
        unpack(&lying, &dest, limits)
            .unwrap_err()
            .to_string()
            .contains("大小对不上")
    );
    // 目录里说数据一直伸到目录里。
    let overlapping = build(&[Spec::new("init.lua", "abc")], &[], |out| {
        let cd = cd_offset(out);
        out[cd + 20..cd + 24].copy_from_slice(&0x7fff_ffffu32.to_le_bytes());
    });
    assert!(
        unpack(&overlapping, &dest, limits)
            .unwrap_err()
            .to_string()
            .contains("目录")
    );
    // 不认识的压缩方法。读的是目录里写的方法，不是本地文件头里的。
    let mut method = build(&[Spec::new("init.lua", "abc")], &[], |_| {});
    let cd = cd_offset(&method);
    method[cd + 10..cd + 12].copy_from_slice(&99u16.to_le_bytes());
    assert!(
        unpack(&method, &dest, limits)
            .unwrap_err()
            .to_string()
            .contains("压缩方法")
    );
    assert!(listed(&dest).is_empty());
}

#[test]
fn existing_files_are_not_overwritten_and_duplicates_are_refused() {
    let fx = scratch("dup");
    let dest = dest_under(&fx.0);
    write(&dest.join("mod.toml"), "keep");
    let zip = build(&[Spec::new("mod.toml", "new")], &[], |_| {});
    assert!(matches!(
        unpack(&zip, &dest, PackLimits::default()),
        Err(PackError::Io(_))
    ));
    assert_eq!(fs::read_to_string(dest.join("mod.toml")).unwrap(), "keep");

    let fresh = fx.0.join("fresh");
    fs::create_dir_all(&fresh).unwrap();
    let twice = build(
        &[Spec::new("a.txt", "1"), Spec::new("a.txt", "2")],
        &[],
        |_| {},
    );
    assert!(unpack(&twice, &fresh, PackLimits::default()).is_err());
    // Windows 上不分大小写，这两个在那里是同一个文件。
    let case = build(
        &[Spec::new("Mod.toml", "1"), Spec::new("mod.toml", "2")],
        &[],
        |_| {},
    );
    assert!(unpack(&case, &fresh, PackLimits::default()).is_err());
    assert!(listed(&fresh).is_empty());
}

#[test]
fn a_path_that_is_both_a_file_and_a_folder_is_refused_before_anything_is_written() {
    let fx = scratch("clash");
    let dest = dest_under(&fx.0);
    for specs in [
        vec![Spec::new("a", "1"), Spec::new("a/b", "2")],
        vec![Spec::new("a/b", "2"), Spec::new("a", "1")],
        // 不分大小写的盘上 A 与 a 是同一个名字。
        vec![Spec::new("A", "1"), Spec::new("a/b", "2")],
    ] {
        let zip = build(&specs, &[], |_| {});
        let error = unpack(&zip, &dest, PackLimits::default()).unwrap_err();
        assert!(error.to_string().contains("既是文件又是文件夹"), "{error}");
        assert!(listed(&dest).is_empty(), "拦下了却写了文件");
    }
}

#[test]
fn names_are_checked_the_same_way_both_directions() {
    assert_eq!(
        check_name("mod.toml").unwrap(),
        Some(PathBuf::from("mod.toml"))
    );
    assert_eq!(
        check_name("assets/icons/tail.png").unwrap(),
        Some(PathBuf::from("assets/icons/tail.png"))
    );
    assert_eq!(check_name("assets/").unwrap(), None);
    assert_eq!(
        check_name("日本語.lua").unwrap(),
        Some(PathBuf::from("日本語.lua"))
    );
    assert_eq!(
        check_name("sp ace.txt").unwrap(),
        Some(PathBuf::from("sp ace.txt"))
    );
    // 以两个点开头的文件名不是往上爬。
    assert_eq!(
        check_name("..hidden").unwrap(),
        Some(PathBuf::from("..hidden"))
    );
    assert_eq!(check_name("./a/b").unwrap(), Some(PathBuf::from("a/b")));
    assert!(check_name("a/..").is_err());
    assert!(check_name("a:b").is_err());
    assert!(check_name("a/b:c/d").is_err());
}

#[test]
#[cfg(unix)]
fn packing_refuses_symlinks_and_files_over_the_limit() {
    let fx = scratch("pack-refuse");
    let dir = fx.0.join("mod");
    write(&dir.join("mod.toml"), "id = \"a\"\n");
    std::os::unix::fs::symlink("/etc/hosts", dir.join("hosts")).unwrap();
    let error = pack_dir(&dir, PackLimits::default()).err().unwrap();
    assert!(error.to_string().contains("符号链接"), "{error}");
    fs::remove_file(dir.join("hosts")).unwrap();
    write(&dir.join("big.bin"), vec![7u8; 20_000]);
    let error = pack_dir(&dir, small_limits()).err().unwrap();
    assert!(error.to_string().contains("big.bin"), "{error}");
    assert!(pack_dir(&dir, PackLimits::default()).is_ok());
}

#[test]
fn find_mod_dir_needs_a_manifest_somewhere() {
    let fx = scratch("find");
    assert!(
        find_mod_dir(&fx.0)
            .unwrap_err()
            .to_string()
            .contains("mod.toml")
    );
    // 套了一层文件夹，旁边还有别的零碎。Mac 上打的包常带着 __MACOSX。
    write(&fx.0.join("polite-cat-main/mod.toml"), "id = \"x\"\n");
    fs::create_dir_all(fx.0.join("__MACOSX")).unwrap();
    write(&fx.0.join("readme.txt"), "hi");
    assert_eq!(find_mod_dir(&fx.0).unwrap(), fx.0.join("polite-cat-main"));
    // 两个文件夹都像 mod，说不清是哪个。
    write(&fx.0.join("other/mod.toml"), "id = \"y\"\n");
    assert!(find_mod_dir(&fx.0).is_err());
}

#[test]
fn write_archive_rejects_name_exceeding_u16() {
    let huge = "a".repeat(u16::MAX as usize + 1);
    let err = write_archive(&[(huge, b"x".to_vec())]).unwrap_err();
    assert!(matches!(err, PackError::Unsafe(_)), "{err:?}");
}
