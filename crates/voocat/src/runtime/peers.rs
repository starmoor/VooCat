//! 同伴在场同步：把本实例的位置与朝向原子写入共享目录，并读取同机其他活着的猫。

use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use whisker_core::{
    event::{PeerAction, PeerCat},
    geom::Point,
    paths::is_safe_id,
    time::UnixMs,
};

/// 在场心跳的写入与扫描间隔，毫秒。
pub(super) const PEER_SYNC_MS: u64 = 1_000;
/// 超过这么久没更新的心跳视为已退出或崩溃，不计入存活同伴。
pub(super) const PEER_STALE_MS: u64 = 5_000;
/// 超过这么久没更新的残留心跳文件顺手清理，避免崩溃实例长期堆积孤儿文件。
const PEER_ORPHAN_MS: u64 = 60_000;
/// Windows 下 `ERROR_SHARING_VIOLATION`，并发读或杀软扫描时短暂出现。
const WIN_SHARING_VIOLATION: i32 = 32;
/// 单个在场心跳文件的最大字节数，防止异常大文件拖慢主循环。
const MAX_PRESENCE_BYTES: u64 = 16 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PresenceFile {
    id: String,
    pid: u32,
    x: i32,
    y: i32,
    head_x: i32,
    head_y: i32,
    facing_left: bool,
    updated_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    action: Option<String>,
}

fn encode_action(action: Option<PeerAction>) -> Option<String> {
    match action {
        Some(PeerAction::Yawn) => Some("yawn".to_string()),
        Some(PeerAction::Stretch) => Some("stretch".to_string()),
        None => None,
    }
}

fn decode_action(raw: Option<&str>) -> Option<PeerAction> {
    match raw {
        Some("yawn") => Some(PeerAction::Yawn),
        Some("stretch") => Some(PeerAction::Stretch),
        _ => None,
    }
}

fn presence_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.json"))
}

/// 原子写入本实例的在场心跳文件。Windows 并发读可能短暂拒收重命名，短退避重试并在失败时清理临时文件。
pub(super) fn write_presence(
    dir: &Path,
    id: &str,
    pos: Point,
    head: Point,
    facing_left: bool,
    action: Option<PeerAction>,
    now: UnixMs,
) -> io::Result<()> {
    static NEXT_TMP: AtomicU64 = AtomicU64::new(0);
    if !is_safe_id(id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("非法的实例 id：{id}"),
        ));
    }
    fs::create_dir_all(dir)?;
    let record = PresenceFile {
        id: id.to_string(),
        pid: std::process::id(),
        x: pos.x,
        y: pos.y,
        head_x: head.x,
        head_y: head.y,
        facing_left,
        updated_ms: now.0,
        action: encode_action(action),
    };
    let bytes = serde_json::to_vec(&record).map_err(io::Error::other)?;
    let target = presence_path(dir, id);
    let seq = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!("{id}.{}.{seq}.tmp", std::process::id()));
    if let Err(err) = fs::write(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    for attempt in 0..4 {
        match fs::rename(&tmp, &target) {
            Ok(()) => return Ok(()),
            Err(err)
                if attempt < 3
                    && (err.kind() == io::ErrorKind::PermissionDenied
                        || err.raw_os_error() == Some(WIN_SHARING_VIOLATION)) =>
            {
                thread::sleep(Duration::from_millis(5 * (attempt + 1)));
            }
            Err(err) => {
                let _ = fs::remove_file(&tmp);
                return Err(err);
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "重命名在场心跳文件失败",
    ))
}

/// 退出时删掉本实例的心跳文件，让同伴立刻感知离场。
pub(super) fn remove_presence(dir: &Path, id: &str) {
    if is_safe_id(id) {
        let _ = fs::remove_file(presence_path(dir, id));
    }
}

#[derive(Deserialize)]
struct PresenceStamp {
    id: String,
    updated_ms: u64,
}

/// 以不跟随符号链接且限长的方式读取单个在场心跳文件的原始字节。
fn read_presence_bytes(path: &Path) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_PRESENCE_BYTES {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut raw = Vec::new();
    file.take(MAX_PRESENCE_BYTES + 1)
        .read_to_end(&mut raw)
        .ok()?;
    (raw.len() as u64 <= MAX_PRESENCE_BYTES).then_some(raw)
}

/// 以不跟随符号链接且限长的方式读取单个在场心跳文件，并校验 `id` 合法性。
fn read_presence_file(path: &Path) -> Option<PresenceFile> {
    let raw = read_presence_bytes(path)?;
    let record: PresenceFile = serde_json::from_slice(&raw).ok()?;
    is_safe_id(&record.id).then_some(record)
}

/// 扫描共享目录里仍在 `fresh_ms` 心跳期内的实例 id（不跟随符号链接、限长读取，兼容最小心跳字段）。
pub(crate) fn fresh_peer_ids(
    dir: &Path,
    now_ms: u64,
    fresh_ms: u64,
) -> std::collections::BTreeSet<String> {
    let mut active = std::collections::BTreeSet::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return active;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Some(raw) = read_presence_bytes(&path) else {
            continue;
        };
        let Ok(stamp) = serde_json::from_slice::<PresenceStamp>(&raw) else {
            continue;
        };
        if is_safe_id(&stamp.id) && now_ms.saturating_sub(stamp.updated_ms) <= fresh_ms {
            active.insert(stamp.id);
        }
    }
    active
}

/// 读取共享目录里其他活着的同伴猫及其有效动作标记，跳过自己与超时心跳，清理久远残留文件，按 id 排序。
pub(super) fn read_peers_with_actions(
    dir: &Path,
    self_id: &str,
    now: UnixMs,
) -> (Vec<PeerCat>, Vec<(String, PeerAction)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (Vec::new(), Vec::new());
    };
    let mut peers = Vec::new();
    let mut actions = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Some(record) = read_presence_file(&path) else {
            continue;
        };
        if record.id == self_id {
            continue;
        }
        // 时钟回拨时 updated_ms 可能略大于 now，saturating_sub 视为新鲜。
        let age = now.0.saturating_sub(record.updated_ms);
        if age > PEER_STALE_MS {
            if age > PEER_ORPHAN_MS {
                let _ = fs::remove_file(&path);
            }
            continue;
        }
        if let Some(action) = decode_action(record.action.as_deref()) {
            actions.push((record.id.clone(), action));
        }
        peers.push(PeerCat {
            id: record.id,
            pos: Point::new(record.x, record.y),
            head: Point::new(record.head_x, record.head_y),
            facing_left: record.facing_left,
        });
    }
    peers.sort_by(|a, b| a.id.cmp(&b.id));
    actions.sort_by(|a, b| a.0.cmp(&b.0));
    (peers, actions)
}

/// 读取共享目录里其他活着的同伴猫，跳过自己与超时心跳，清理久远残留文件，按 id 排序。
pub(super) fn read_peers(dir: &Path, self_id: &str, now: UnixMs) -> Vec<PeerCat> {
    read_peers_with_actions(dir, self_id, now).0
}

#[cfg(test)]
mod tests {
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
}
