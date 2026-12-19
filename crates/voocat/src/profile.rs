//! 实例档案：每个实例自己的数值、性格、年龄、品种、位置与心思进度，存成 JSON。启动时读，运行中定期写。
//! 窗口标题这类带隐私的东西不在这里，它只在共享的使用记录里。

use std::{io, path::Path};

use serde::{Deserialize, Serialize};
use whisker_core::{
    geom::Point,
    stats::{Breed, Needs, Personality, sanitize_age},
    time::{LocalDay, UnixMs},
    world::Snapshot,
};

/// 档案格式版本（v2：性格改为三维 `[temperament, affectionate, curious]`，新增 `age_months` 与 `breed`）。
pub const VERSION: u32 = 2;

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

/// 兼容 v2 三维 `[temperament, affectionate, curious]` 与 v1 四维 `[lively, affectionate, curious, chill]`。
fn deserialize_personality<'de, D>(deserializer: D) -> Result<Option<[f32; 3]>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(raw) = Option::<Vec<f32>>::deserialize(deserializer)? else {
        return Ok(None);
    };
    match raw.as_slice() {
        &[temperament, affectionate, curious] => {
            if temperament.is_finite() && affectionate.is_finite() && curious.is_finite() {
                Ok(Some([temperament, affectionate, curious]))
            } else {
                Ok(None)
            }
        }
        &[lively, affectionate, curious, chill] => {
            if !lively.is_finite()
                || !affectionate.is_finite()
                || !curious.is_finite()
                || !chill.is_finite()
            {
                return Ok(None);
            }
            let temperament = ((lively.clamp(0.0, 100.0) + (100.0 - chill.clamp(0.0, 100.0)))
                * 0.5)
                .clamp(0.0, 100.0);
            Ok(Some([
                temperament,
                affectionate.clamp(0.0, 100.0),
                curious.clamp(0.0, 100.0),
            ]))
        }
        other => Err(serde::de::Error::invalid_length(
            other.len(),
            &"an array of length 3 or 4",
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub version: u32,
    /// 上次存档的墙钟毫秒。
    pub saved_at: u64,
    pub pos: (i32, i32),
    pub nest: (i32, i32),
    pub needs: [f32; 5],
    /// 健康值，缺省时回落到 85.0。
    #[serde(default = "default_health")]
    pub health: f32,
    /// 肌肉量，缺省时回落到 35.0。
    #[serde(default = "default_muscle")]
    pub muscle: f32,
    /// 性格三维 `[先天底色, 粘人, 好奇]`；实际活泼/慵懒由年龄与身体状态实时计算。
    #[serde(default, deserialize_with = "deserialize_personality")]
    pub personality: Option<[f32; 3]>,
    /// 年龄（月，无寿命死亡）。
    #[serde(default)]
    pub age_months: Option<f32>,
    /// 猫咪品种标识（如 `orange_tabby`）。
    #[serde(default)]
    pub breed: Option<String>,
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
            personality: Some([p.temperament, p.affectionate, p.curious]),
            age_months: Some(snapshot.age_months),
            breed: Some(snapshot.breed.as_str().to_string()),
            water_mark: snapshot.marks.0.map(|t| t.0),
            morning_done: snapshot.marks.1.map(|d| d.0),
            memory: Vec::new(),
        }
    }

    /// 转回内核的快照。数值里的坏值会被内核收进范围。
    pub fn to_snapshot(
        &self,
        fallback_personality: Personality,
        fallback_age_months: f32,
        fallback_breed: Breed,
    ) -> Snapshot {
        let [hunger, thirst, fatigue, weight, happiness] = self.needs;
        let personality = match self.personality {
            Some([temperament, affectionate, curious]) => Personality {
                temperament,
                affectionate,
                curious,
            },
            None => fallback_personality,
        };
        let age_months = self.age_months.map_or(fallback_age_months, sanitize_age);
        let breed = self
            .breed
            .as_deref()
            .and_then(Breed::parse)
            .unwrap_or(fallback_breed);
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
            age_months,
            breed,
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

/// 写档案。经 `settings::atomic_write` 刷盘并原子替换，写一半断电也不会留下半截 JSON。
pub fn save(path: &Path, profile: &Profile) -> io::Result<()> {
    let text = serde_json::to_string_pretty(profile)
        .map_err(|e| io::Error::other(format!("档案序列化失败：{e}")))?;
    crate::settings::atomic_write(path, text.as_bytes())
}

#[cfg(test)]
mod cases;
