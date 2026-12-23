//! 实例档案：每个实例自己的数值、性格、年龄、品种、位置与心思进度，存成 JSON。启动时读，运行中定期写。
//! 窗口标题这类带隐私的东西不在这里，它只在共享的使用记录里。

use std::{collections::BTreeMap, io, path::Path};

use serde::{Deserialize, Serialize};
use whisker_core::{
    geom::Point,
    stats::{
        Breed, MetabolicState, Needs, Personality, Sex, TasteProfile,
        bonding::{TRUST_INITIAL, TRUST_MAX, TRUST_MIN, TrustState},
        circadian::{OWNER_PEAK_OFFSET_MAX_HOURS, OWNER_PEAK_OFFSET_MIN_HOURS},
        habits::PlayHabits,
        sanitize_age,
    },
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

fn sanitize_need(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 100.0)
    } else {
        50.0
    }
}

fn sanitize_need_with(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 100.0)
    } else {
        fallback
    }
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
    /// 胆量/钝感（0..=100）；旧档案缺失时按实例种子/默认无损回填。
    #[serde(default)]
    pub boldness: Option<f32>,
    /// 年龄（月，无寿命死亡）。
    #[serde(default)]
    pub age_months: Option<f32>,
    /// 猫咪品种标识（如 `orange_tabby`）。
    #[serde(default)]
    pub breed: Option<String>,
    /// 猫咪性别标识（`male` / `female`）。
    #[serde(default)]
    pub sex: Option<String>,
    /// 代谢稳态标识（`intact` / `neutered`）。
    #[serde(default)]
    pub metabolic_state: Option<String>,
    /// 先天口味偏置映射（`FoodId -> [0.85, 1.15]`）。
    #[serde(default)]
    pub taste_profile: Option<BTreeMap<String, f32>>,
    /// 长期信任值（`0.0..=100.0`，旧档案缺失时无损回落默认 `35.0`）。
    #[serde(default)]
    pub trust: Option<f32>,
    /// 历史最高信任峰值（旧档案缺失时回落 `trust`）。
    #[serde(default)]
    pub peak_trust: Option<f32>,
    /// 5 类习得玩耍偏好倍率 `[yarn_ball, peek_box, sunbath, cozy_nest, scratch_break]`。
    #[serde(default)]
    pub play_habits: Option<[f32; 5]>,
    /// 主人作息昼夜偏移小时（`[-2.5, +2.5]`）。
    #[serde(default)]
    pub owner_peak_hour_offset: Option<f32>,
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
            boldness: Some(p.boldness),
            age_months: Some(snapshot.age_months),
            breed: Some(snapshot.breed.as_str().to_string()),
            sex: Some(snapshot.sex.as_str().to_string()),
            metabolic_state: Some(snapshot.metabolic_state.as_str().to_string()),
            taste_profile: Some(snapshot.taste_profile.0.clone()),
            trust: Some(snapshot.trust),
            peak_trust: Some(snapshot.peak_trust),
            play_habits: Some(snapshot.play_habits.weights()),
            owner_peak_hour_offset: Some(snapshot.owner_peak_hour_offset),
            water_mark: snapshot.marks.0.map(|t| t.0),
            morning_done: snapshot.marks.1.map(|d| d.0),
            memory: Vec::new(),
        }
    }

    /// 清洗档案里的非有限值、越界值与脏记忆条目（就地收敛）。
    pub fn sanitize(&mut self) {
        for v in &mut self.needs {
            *v = sanitize_need(*v);
        }
        self.health = sanitize_need_with(self.health, default_health());
        self.muscle = sanitize_need_with(self.muscle, default_muscle());
        self.personality = self.personality.and_then(|[t, a, c]| {
            (t.is_finite() && a.is_finite() && c.is_finite()).then_some([
                t.clamp(0.0, 100.0),
                a.clamp(0.0, 100.0),
                c.clamp(0.0, 100.0),
            ])
        });
        self.boldness = self
            .boldness
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.0, 100.0));
        self.age_months = self.age_months.map(sanitize_age);
        self.taste_profile = self.taste_profile.take().map(|map| {
            let mut taste = TasteProfile(map);
            taste.sanitize();
            taste.0
        });
        self.trust = self
            .trust
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(TRUST_MIN, TRUST_MAX));
        self.peak_trust = self
            .peak_trust
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(self.trust.unwrap_or(TRUST_INITIAL), TRUST_MAX));
        self.play_habits = self.play_habits.map(|arr| {
            PlayHabits {
                yarn_ball: arr[0],
                peek_box: arr[1],
                sunbath: arr[2],
                cozy_nest: arr[3],
                scratch_break: arr[4],
            }
            .weights()
        });
        self.owner_peak_hour_offset = self
            .owner_peak_hour_offset
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(OWNER_PEAK_OFFSET_MIN_HOURS, OWNER_PEAK_OFFSET_MAX_HOURS));
        self.memory = sanitize_memory(std::mem::take(&mut self.memory));
    }

    /// 转回内核的快照（兼容旧 3 参数调用，缺失生物基线回落默认值）。数值里的坏值会被收进范围。
    #[cfg(test)]
    pub fn to_snapshot(
        &self,
        fallback_personality: Personality,
        fallback_age_months: f32,
        fallback_breed: Breed,
    ) -> Snapshot {
        self.to_snapshot_with_bio(
            fallback_personality,
            fallback_age_months,
            fallback_breed,
            Sex::default(),
            MetabolicState::default(),
            &TasteProfile::default(),
        )
    }

    /// 转回内核的快照；旧档案缺失 `boldness`、`sex`、`metabolic_state`、`taste_profile` 时按实例种子回填并清洗。
    pub fn to_snapshot_with_bio(
        &self,
        fallback_personality: Personality,
        fallback_age_months: f32,
        fallback_breed: Breed,
        fallback_sex: Sex,
        fallback_metabolic_state: MetabolicState,
        fallback_taste_profile: &TasteProfile,
    ) -> Snapshot {
        let [hunger, thirst, fatigue, weight, happiness] = self.needs.map(sanitize_need);
        let fb_p = fallback_personality.sanitized();
        let boldness = self
            .boldness
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(0.0, 100.0))
            .unwrap_or(fb_p.boldness);
        let personality = match self.personality {
            Some([temperament, affectionate, curious]) => Personality {
                temperament,
                affectionate,
                curious,
                boldness,
            }
            .sanitized(),
            None => Personality { boldness, ..fb_p }.sanitized(),
        };
        let age_months = self.age_months.map_or(fallback_age_months, sanitize_age);
        let breed = self
            .breed
            .as_deref()
            .and_then(Breed::parse)
            .unwrap_or(fallback_breed);
        let sex = self
            .sex
            .as_deref()
            .and_then(Sex::parse)
            .unwrap_or(fallback_sex);
        let metabolic_state = self
            .metabolic_state
            .as_deref()
            .and_then(MetabolicState::parse)
            .unwrap_or(fallback_metabolic_state);
        let mut taste_profile = match &self.taste_profile {
            Some(map) => TasteProfile(map.clone()),
            None => fallback_taste_profile.clone(),
        };
        taste_profile.fill_missing_from(fallback_taste_profile);
        let trust_state = TrustState::from_persisted(
            self.trust.unwrap_or(TRUST_INITIAL),
            self.peak_trust
                .unwrap_or(self.trust.unwrap_or(TRUST_INITIAL)),
        );
        let play_habits = self
            .play_habits
            .map(|arr| {
                PlayHabits {
                    yarn_ball: arr[0],
                    peek_box: arr[1],
                    sunbath: arr[2],
                    cozy_nest: arr[3],
                    scratch_break: arr[4],
                }
                .sanitized()
            })
            .unwrap_or_default();
        let owner_peak_hour_offset = self
            .owner_peak_hour_offset
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(OWNER_PEAK_OFFSET_MIN_HOURS, OWNER_PEAK_OFFSET_MAX_HOURS))
            .unwrap_or(0.0);
        Snapshot {
            pos: Point::new(self.pos.0, self.pos.1),
            nest: Point::new(self.nest.0, self.nest.1),
            needs: Needs {
                hunger,
                thirst,
                fatigue,
                weight,
                happiness,
                health: sanitize_need_with(self.health, default_health()),
                muscle: sanitize_need_with(self.muscle, default_muscle()),
            },
            personality,
            age_months,
            breed,
            sex,
            metabolic_state,
            taste_profile,
            trust: trust_state.value(),
            peak_trust: trust_state.peak(),
            play_habits,
            owner_peak_hour_offset,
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
    // 记忆、浮点数值与口味映射从盘上回来要收回合法范围内。写进去的都过了上限，但档案是手改得了的。
    profile.sanitize();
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
