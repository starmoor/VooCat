//! mod 包路径安全门禁、反斜杠兼容、异常归档拦截与 0x7075 Unicode 路径测试。
//! 子模块导航：0x7075 Unicode 路径扩展字段解码与门禁测试见 `safety_and_unicode/unicode_path.rs`。

use super::*;

mod unicode_path;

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
