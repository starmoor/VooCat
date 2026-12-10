//! SFNT/TTC 字体解析与简体中文/字重优先选择单元测试。

use super::*;

fn build_name_table(entries: &[(u16, &str)]) -> Vec<u8> {
    let str_off = 6 + entries.len() * 12;
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_be_bytes());
    out.extend_from_slice(&(str_off as u16).to_be_bytes());
    let mut strings = Vec::new();
    for &(nid, text) in entries {
        let encoded: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        out.extend_from_slice(&3u16.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&0x0409u16.to_be_bytes());
        out.extend_from_slice(&nid.to_be_bytes());
        out.extend_from_slice(&(encoded.len() as u16).to_be_bytes());
        out.extend_from_slice(&(strings.len() as u16).to_be_bytes());
        strings.extend_from_slice(&encoded);
    }
    out.extend_from_slice(&strings);
    out
}

fn build_ttc(faces: &[(&str, &str, u16)]) -> Vec<u8> {
    let count = faces.len();
    let hdr_len = 12 + count * 4;
    let mut buf = vec![0u8; hdr_len];
    buf[0..4].copy_from_slice(b"ttcf");
    buf[4..8].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    buf[8..12].copy_from_slice(&(count as u32).to_be_bytes());
    let mut offsets = Vec::with_capacity(count);
    for &(fam, sub, weight) in faces {
        let face_off = buf.len() as u32;
        offsets.push(face_off);
        let name_tbl = build_name_table(&[(1, fam), (2, sub), (16, fam), (17, sub)]);
        let mut os2_tbl = vec![0u8; 6];
        os2_tbl[4..6].copy_from_slice(&weight.to_be_bytes());
        let dir_end = buf.len() + 12 + 2 * 16;
        let name_off = dir_end as u32;
        let os2_off = (dir_end + name_tbl.len()) as u32;
        buf.extend_from_slice(&[0, 1, 0, 0]);
        buf.extend_from_slice(&2u16.to_be_bytes());
        buf.extend_from_slice(&[0; 6]);
        buf.extend_from_slice(b"OS/2");
        buf.extend_from_slice(&0u32.to_be_bytes());
        buf.extend_from_slice(&os2_off.to_be_bytes());
        buf.extend_from_slice(&(os2_tbl.len() as u32).to_be_bytes());
        buf.extend_from_slice(b"name");
        buf.extend_from_slice(&0u32.to_be_bytes());
        buf.extend_from_slice(&name_off.to_be_bytes());
        buf.extend_from_slice(&(name_tbl.len() as u32).to_be_bytes());
        buf.extend_from_slice(&name_tbl);
        buf.extend_from_slice(&os2_tbl);
    }
    for (i, off) in offsets.into_iter().enumerate() {
        let pos = 12 + i * 4;
        buf[pos..pos + 4].copy_from_slice(&off.to_be_bytes());
    }
    buf
}

#[test]
fn select_best_face_prefers_sc_and_requested_weight_in_ttc() {
    let raw = build_ttc(&[
        ("PingFang HK", "Ultralight", 200),
        ("PingFang TC", "Regular", 400),
        (".PingFang SC", "Regular", 400),
        ("PingFang SC", "Light", 300),
        ("PingFang SC", "Regular", 400),
        ("PingFang SC", "Medium", 500),
        ("PingFang SC", "Semibold", 600),
    ]);
    let path = std::env::temp_dir().join("voocat_test_pingfang.ttc");
    std::fs::write(&path, &raw).unwrap();

    let p400 = select_best_face(&path, 400).unwrap();
    assert_eq!(p400.index, 4);
    assert_eq!(p400.family1.as_deref(), Some("PingFang SC"));
    assert!(p400.exact_weight);

    let p300 = select_best_face(&path, 300).unwrap();
    assert_eq!(p300.index, 3);
    assert!(p300.exact_weight);

    let p500 = select_best_face(&path, 500).unwrap();
    assert_eq!(p500.index, 5);
    assert!(p500.exact_weight);

    let p600 = select_best_face(&path, 600).unwrap();
    assert_eq!(p600.index, 6);
    assert!(p600.exact_weight);

    let _ = std::fs::remove_file(&path);
}

#[test]
fn select_best_face_prefers_heiti_sc_over_tc() {
    let raw = build_ttc(&[("Heiti TC", "Medium", 500), ("Heiti SC", "Medium", 500)]);
    let path = std::env::temp_dir().join("voocat_test_heiti.ttc");
    std::fs::write(&path, &raw).unwrap();
    let pick = select_best_face(&path, 400).unwrap();
    assert_eq!(pick.index, 1);
    assert_eq!(pick.family1.as_deref(), Some("Heiti SC"));
    let _ = std::fs::remove_file(&path);
}
