//! mod 包打包解包往返确定性与第三方工具生成 zip 兼容读取测试。

use super::*;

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
