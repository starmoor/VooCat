//! mod 包路径安全门禁、反斜杠兼容、异常归档拦截与 0x7075 Unicode 路径测试。

use super::*;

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
