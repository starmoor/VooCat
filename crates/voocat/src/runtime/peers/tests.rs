//! 同伴在场同步单元测试：心跳读写、过期过滤、孤儿清理与动作字段往返。

use super::*;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("voocat-peers-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn writes_reads_filters_stale_and_cleans_orphans() {
    let dir = scratch("roundtrip");
    write_presence(
        &dir,
        "cat-a",
        Point::new(100, 700),
        Point::new(229, 865),
        false,
        Some(PeerAction::Stretch),
        UnixMs(100_000),
    )
    .unwrap();
    write_presence(
        &dir,
        "cat-b",
        Point::new(500, 700),
        Point::new(563, 865),
        true,
        None,
        UnixMs(102_000),
    )
    .unwrap();
    // 过期但未满清理阈值的心跳：不计入同伴，但暂不删。
    write_presence(
        &dir,
        "cat-stale",
        Point::new(900, 700),
        Point::new(963, 865),
        false,
        Some(PeerAction::Yawn),
        UnixMs(90_000),
    )
    .unwrap();
    // 久远崩溃残留：扫描时顺手删掉。
    write_presence(
        &dir,
        "cat-orphan",
        Point::new(900, 700),
        Point::new(963, 865),
        false,
        None,
        UnixMs(10_000),
    )
    .unwrap();
    // 损坏文件与临时文件都不应影响读取。
    fs::write(dir.join("broken.json"), b"{bad").unwrap();
    fs::write(dir.join("cat-c.123.0.tmp"), b"{}").unwrap();

    let (peers, actions) = read_peers_with_actions(&dir, "cat-a", UnixMs(103_000));
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].id, "cat-b");
    assert_eq!(peers[0].pos, Point::new(500, 700));
    assert_eq!(peers[0].head, Point::new(563, 865));
    assert!(peers[0].facing_left);
    assert!(actions.is_empty());
    assert!(dir.join("cat-stale.json").exists());
    assert!(!dir.join("cat-orphan.json").exists());

    remove_presence(&dir, "cat-b");
    assert!(read_peers(&dir, "cat-a", UnixMs(103_000)).is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn action_roundtrip_legacy_compat_invalid_and_stale_filtered() {
    let dir = scratch("actions");
    write_presence(
        &dir,
        "cat-self",
        Point::new(100, 700),
        Point::new(200, 800),
        false,
        Some(PeerAction::Yawn),
        UnixMs(200_000),
    )
    .unwrap();
    write_presence(
        &dir,
        "cat-yawn",
        Point::new(300, 700),
        Point::new(400, 800),
        false,
        Some(PeerAction::Yawn),
        UnixMs(200_000),
    )
    .unwrap();
    write_presence(
        &dir,
        "cat-stretch",
        Point::new(500, 700),
        Point::new(600, 800),
        true,
        Some(PeerAction::Stretch),
        UnixMs(200_000),
    )
    .unwrap();
    // 过期同伴即使带合法动作也不应透传。
    write_presence(
        &dir,
        "cat-stale",
        Point::new(700, 700),
        Point::new(800, 800),
        false,
        Some(PeerAction::Yawn),
        UnixMs(190_000),
    )
    .unwrap();
    // 旧版 JSON 缺少 action 字段仍须正常读取。
    fs::write(
        dir.join("cat-legacy.json"),
        r#"{"id":"cat-legacy","pid":1,"x":50,"y":60,"head_x":70,"head_y":80,"facing_left":false,"updated_ms":200000}"#,
    )
    .unwrap();
    // 非法 action 字符串须安全忽略，但不丢弃同伴在场信息。
    fs::write(
        dir.join("cat-invalid.json"),
        r#"{"id":"cat-invalid","pid":2,"x":50,"y":60,"head_x":70,"head_y":80,"facing_left":false,"updated_ms":200000,"action":"dance"}"#,
    )
    .unwrap();

    let (peers, actions) = read_peers_with_actions(&dir, "cat-self", UnixMs(201_000));
    assert_eq!(peers.len(), 4);
    assert_eq!(
        actions,
        vec![
            ("cat-stretch".to_string(), PeerAction::Stretch),
            ("cat-yawn".to_string(), PeerAction::Yawn),
        ]
    );
    // None 时 skip_serializing_if 不写出 action 键。
    write_presence(
        &dir,
        "cat-none",
        Point::new(0, 0),
        Point::new(0, 0),
        false,
        None,
        UnixMs(201_000),
    )
    .unwrap();
    let raw_none = fs::read_to_string(dir.join("cat-none.json")).unwrap();
    assert!(!raw_none.contains("\"action\""));

    let _ = fs::remove_dir_all(&dir);
}
