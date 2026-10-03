//! 实例档案：每个实例自己的数值、性格、位置与心思进度，存成 JSON。启动时读，运行中定期写。
//! 窗口标题这类带隐私的东西不在这里，它只在共享的使用记录里。

use std::{io, path::Path};

use serde::{Deserialize, Serialize};
use whisker_core::{
    geom::Point,
    stats::{Needs, Personality},
    time::{LocalDay, UnixMs},
    world::Snapshot,
};

/// 档案格式版本，只做记录，读的时候不拦：新文件里多出来的字段忽略，版本对不上时由运行时记一句日志。
/// 往档案加字段时要带上 `#[serde(default)]`，旧文件才读得回来，否则缺字段会被当成坏档案改名掉。
pub const VERSION: u32 = 1;

/// 关于主人的记忆最多留这么多条，超了丢最早的。
pub const MAX_MEMORY_NOTES: usize = 60;
/// 一条记忆最多这么多字。每次提问都整份带进提示词。
pub const MAX_NOTE_CHARS: usize = 200;

fn default_health() -> f32 {
    Needs::default().health
}

fn default_muscle() -> f32 {
    Needs::default().muscle
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub version: u32,
    /// 上次存档的墙钟毫秒。
    pub saved_at: u64,
    pub pos: (i32, i32),
    pub nest: (i32, i32),
    pub needs: [f32; 5],
    /// 健康值，旧档案缺省时回落到 85.0。
    #[serde(default = "default_health")]
    pub health: f32,
    /// 肌肉量，旧档案缺省时回落到 35.0。
    #[serde(default = "default_muscle")]
    pub muscle: f32,
    /// 性格四维 [活泼, 粘人, 好奇, 慵懒]；旧档案缺省为 None，由运行时沿用种子生成的性格。
    #[serde(default)]
    pub personality: Option<[f32; 4]>,
    /// 上次说喝水提醒的墙钟毫秒。
    pub water_mark: Option<u64>,
    /// 说过早上好的那一天。
    pub morning_done: Option<u32>,
    /// 关于主人的长期记忆。
    #[serde(default)]
    pub memory: Vec<String>,
}

impl Profile {
    pub fn from_snapshot(snapshot: &Snapshot, saved_at: UnixMs) -> Profile {
        let n = snapshot.needs;
        let p = snapshot.personality;
        Profile {
            version: VERSION,
            saved_at: saved_at.0,
            pos: (snapshot.pos.x, snapshot.pos.y),
            nest: (snapshot.nest.x, snapshot.nest.y),
            needs: [n.hunger, n.thirst, n.fatigue, n.weight, n.happiness],
            health: n.health,
            muscle: n.muscle,
            personality: Some([p.lively, p.affectionate, p.curious, p.chill]),
            water_mark: snapshot.marks.0.map(|t| t.0),
            morning_done: snapshot.marks.1.map(|d| d.0),
            memory: Vec::new(),
        }
    }

    /// 转回内核的快照。数值里的坏值会被内核收进范围。
    pub fn to_snapshot(&self, fallback_personality: Personality) -> Snapshot {
        let [hunger, thirst, fatigue, weight, happiness] = self.needs;
        let personality = match self.personality {
            Some([lively, affectionate, curious, chill]) => Personality {
                lively,
                affectionate,
                curious,
                chill,
            },
            None => fallback_personality,
        };
        Snapshot {
            pos: Point::new(self.pos.0, self.pos.1),
            nest: Point::new(self.nest.0, self.nest.1),
            needs: Needs {
                hunger,
                thirst,
                fatigue,
                weight,
                happiness,
                health: self.health,
                muscle: self.muscle,
            },
            personality,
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
    let mut profile: Profile = serde_json::from_str(&text)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("档案读不出来：{e}")))?;
    // 记忆从盘上回来要收回上限内。写进去的条条都过了上限，但档案是手改得了的。
    profile.memory = sanitize_memory(profile.memory);
    Ok(Some(profile))
}

/// 把一条记忆整理成一行。空的、只剩控制字符的、太长的不要，返回 None。
/// 大模型调 `remember` 给的与档案里读到的都从这儿过。
pub fn clean_memory_note(raw: &str) -> Option<String> {
    let note = crate::reminders::clean_text(raw);
    (1..=MAX_NOTE_CHARS)
        .contains(&note.chars().count())
        .then_some(note)
}

/// 记忆收敛到上限内：空的与太长的丢掉，重复的只留一条，超了条数丢最早的。
pub fn sanitize_memory(notes: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = notes
        .iter()
        .filter_map(|note| clean_memory_note(note))
        .collect();
    let mut seen = std::collections::HashSet::new();
    out.retain(|note| seen.insert(note.clone()));
    if out.len() > MAX_MEMORY_NOTES {
        out.drain(..out.len() - MAX_MEMORY_NOTES);
    }
    out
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
                health: 88.5,
                muscle: 42.0,
            },
            personality: Personality {
                lively: 72.0,
                affectionate: 65.5,
                curious: 54.0,
                chill: 38.5,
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
        assert_eq!(back.to_snapshot(Personality::default()), snapshot());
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

    #[test]
    fn newer_file_keeps_the_known_fields() {
        // 新版本写的文件：多出来的字段忽略，版本号对不上也不拦，缺字段才是坏档案。
        let path = temp_path("newer");
        std::fs::write(
            &path,
            r#"{"version":99,"saved_at":5,"pos":[1,2],"nest":[3,4],"needs":[1.5,2.5,3.5,4.5,5.5],"water_mark":null,"morning_done":null,"mood":"ok"}"#,
        )
        .unwrap();
        let profile = load(&path).unwrap().unwrap();
        assert_eq!(profile.version, 99);
        assert_eq!(profile.pos, (1, 2));
        assert_eq!(profile.needs, [1.5, 2.5, 3.5, 4.5, 5.5]);
        // 旧档案没有 health / muscle / personality 字段时，平滑补默认值且沿用实例性格。
        assert_eq!(profile.health, Needs::default().health);
        assert_eq!(profile.muscle, Needs::default().muscle);
        assert_eq!(profile.personality, None);
        let fallback = Personality::from_seed(42);
        assert_eq!(profile.to_snapshot(fallback).personality, fallback);
        std::fs::write(&path, r#"{"version":99,"saved_at":5}"#).unwrap();
        assert_eq!(load(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn odd_floats_survive_the_file() {
        // 数值是 f32，经 JSON 走一遭要一字不差地回来，档案相等与快照相等的判断才靠得住。
        let path = temp_path("floats");
        let mut snap = snapshot();
        snap.needs = Needs {
            hunger: 0.1,
            thirst: 33.333_33,
            fatigue: 99.609_375,
            weight: 12.5,
            happiness: 70.7,
            health: 84.125,
            muscle: 36.25,
        };
        let profile = Profile::from_snapshot(&snap, UnixMs(9_999));
        save(&path, &profile).unwrap();
        let back = load(&path).unwrap().unwrap();
        assert_eq!(back, profile);
        assert_eq!(back.to_snapshot(Personality::default()), snap);
        let _ = std::fs::remove_file(&path);
    }

    /// 一份其余字段都正常的档案，`memory` 由调用方给。
    fn with_memory(memory: &str) -> String {
        format!(
            r#"{{"version":1,"saved_at":5,"pos":[1,2],"nest":[3,4],"needs":[1.5,2.5,3.5,4.5,5.5],"water_mark":null,"morning_done":null,"memory":{memory}}}"#
        )
    }

    #[test]
    fn memory_comes_back_within_the_caps() {
        let path = temp_path("memory");
        // 写进去的条条都过了上限，正好卡在上限上的也留着，所以正常往返不变。
        let notes = vec!["主人爱喝咖啡".to_string(), "长".repeat(MAX_NOTE_CHARS)];
        assert_eq!(notes[1].chars().count(), MAX_NOTE_CHARS);
        assert_eq!(sanitize_memory(notes.clone()), notes);
        std::fs::write(&path, with_memory(&serde_json::to_string(&notes).unwrap())).unwrap();
        assert_eq!(load(&path).unwrap().unwrap().memory, notes);

        // 旧档案没有 memory 字段：读回是空的，不算坏档案。
        std::fs::write(
            &path,
            r#"{"version":1,"saved_at":5,"pos":[1,2],"nest":[3,4],"needs":[1.5,2.5,3.5,4.5,5.5],"water_mark":null,"morning_done":null}"#,
        )
        .unwrap();
        assert!(load(&path).unwrap().unwrap().memory.is_empty());

        // 手改进档案的一万条记忆：每次提问都整份带进提示词，读回时只留最近的那些。
        let many: Vec<String> = (0..10_000).map(|i| format!("记忆 {i}")).collect();
        std::fs::write(&path, with_memory(&serde_json::to_string(&many).unwrap())).unwrap();
        let memory = load(&path).unwrap().unwrap().memory;
        assert_eq!(memory.len(), MAX_MEMORY_NOTES);
        assert_eq!(memory[0], format!("记忆 {}", 10_000 - MAX_MEMORY_NOTES));
        assert_eq!(memory.last().unwrap(), "记忆 9999");

        // 空的、只剩控制字符的、超长的不算数；重复的只留一条；带换行的并成一行。
        let messy = [
            "   ".to_string(),
            "\u{1}\n".to_string(),
            "长".repeat(MAX_NOTE_CHARS + 1),
            "主人\n爱喝咖啡".to_string(),
            "主人 爱喝咖啡".to_string(),
        ];
        assert_eq!(
            sanitize_memory(messy.to_vec()),
            ["主人 爱喝咖啡"],
            "换行要并成空格，不是把两头的字粘在一起"
        );
        // 类型不对的记忆字段还是坏档案，照旧报出来，不悄悄丢掉。
        std::fs::write(&path, with_memory(r#"{"note":"x"}"#)).unwrap();
        assert_eq!(load(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
        let _ = std::fs::remove_file(&path);
    }
}
