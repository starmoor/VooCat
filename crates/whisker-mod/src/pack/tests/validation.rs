//! mod 包上限校验、损坏归档回滚、重复与冲突路径、符号链接及清单定位的单元测试。

use super::*;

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
