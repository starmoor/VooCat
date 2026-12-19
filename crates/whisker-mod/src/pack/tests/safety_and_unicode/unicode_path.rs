//! ZIP 0x7075 Unicode 路径扩展字段解码与安全门禁测试。

use super::*;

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
