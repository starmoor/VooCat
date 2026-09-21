//! 实例档案：每个实例自己的数值、位置与心思进度，存成 JSON。启动时读，运行中定期写。
//! 窗口标题这类带隐私的东西不在这里，它只在共享的使用记录里。

use std::{io, path::Path};

use serde::{Deserialize, Serialize};
use whisker_core::{
    geom::Point,
    stats::Needs,
    time::{LocalDay, UnixMs},
    world::Snapshot,
};

/// 档案格式版本。改结构时加一，旧版本按缺省值补。
const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub version: u32,
    /// 上次存档的墙钟毫秒。
    pub saved_at: u64,
    pub pos: (i32, i32),
    pub nest: (i32, i32),
    pub needs: [f32; 5],
    /// 上次说喝水提醒的墙钟毫秒。
    pub water_mark: Option<u64>,
    /// 说过早上好的那一天。
    pub morning_done: Option<u32>,
}

impl Profile {
    pub fn from_snapshot(snapshot: &Snapshot, saved_at: UnixMs) -> Profile {
        let n = snapshot.needs;
        Profile {
            version: VERSION,
            saved_at: saved_at.0,
            pos: (snapshot.pos.x, snapshot.pos.y),
            nest: (snapshot.nest.x, snapshot.nest.y),
            needs: [n.hunger, n.thirst, n.fatigue, n.weight, n.happiness],
            water_mark: snapshot.marks.0.map(|t| t.0),
            morning_done: snapshot.marks.1.map(|d| d.0),
        }
    }

    /// 转回内核的快照。数值里的坏值会被内核收进范围。
    pub fn to_snapshot(&self) -> Snapshot {
        let [hunger, thirst, fatigue, weight, happiness] = self.needs;
        Snapshot {
            pos: Point::new(self.pos.0, self.pos.1),
            nest: Point::new(self.nest.0, self.nest.1),
            needs: Needs {
                hunger,
                thirst,
                fatigue,
                weight,
                happiness,
            },
            marks: (self.water_mark.map(UnixMs), self.morning_done.map(LocalDay)),
        }
    }
}

/// 读档案。文件不存在返回 None，坏了返回错误并保留原文件，由调用方决定要不要改名备份。
pub fn load(path: &Path) -> io::Result<Option<Profile>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let profile: Profile = serde_json::from_str(&text)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("档案读不出来：{e}")))?;
    Ok(Some(profile))
}

/// 写档案。先写临时文件再改名，写一半断电也不会留下半截 JSON。
pub fn save(path: &Path, profile: &Profile) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(profile)
        .map_err(|e| io::Error::other(format!("档案序列化失败：{e}")))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod cases {
    use super::*;

    fn temp_path(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("voocat-profile-{tag}-{}.json", std::process::id()))
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            pos: Point::new(10, 20),
            nest: Point::new(5, 6),
            needs: Needs {
                hunger: 31.0,
                thirst: 25.0,
                fatigue: 12.5,
                weight: 33.0,
                happiness: 80.0,
            },
            marks: (Some(UnixMs(123)), Some(LocalDay(20_261_215))),
        }
    }

    #[test]
    fn round_trip_through_file() {
        let path = temp_path("roundtrip");
        assert!(load(&path).unwrap().is_none());
        let profile = Profile::from_snapshot(&snapshot(), UnixMs(9_999));
        save(&path, &profile).unwrap();
        let back = load(&path).unwrap().unwrap();
        assert_eq!(back, profile);
        assert_eq!(back.to_snapshot(), snapshot());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn broken_file_is_an_error_not_silence() {
        let path = temp_path("broken");
        std::fs::write(&path, "{ not json").unwrap();
        let err = load(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        // 坏文件原样留着，方便人工查看。
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        let _ = std::fs::remove_file(&path);
    }
}
