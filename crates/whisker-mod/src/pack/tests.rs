//! mod 包的测试：打包与解包来回、别处做的 zip 也认、危险的路径与超限都被拦下，而且拦下时盘上不留东西。
//! 子模块导航：安全门禁与 Unicode 路径测试 `safety_and_unicode`，限制与校验测试 `validation`。

use std::path::{Path, PathBuf};

use super::*;

mod safety_and_unicode;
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
