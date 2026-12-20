//! 桌面情绪日记 / 每日心情贴纸卡（ID-77）：4 档轻量心情的本地脱敏持久化与 7 日心情微栏格式化。
//! 隐私红线：仅存储 `YYYY-MM-DD` 与 4 档固定枚举，绝不记录自由文本、窗口标题、应用名或文件路径。

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use whisker_core::{paths::AppDirs, time::LocalDay};

use crate::settings::atomic_write;

/// 持久化格式版本号。
const SCHEMA_VERSION: u32 = 1;
/// 持久化文件名（保存在 `shared` 目录下，供多实例共享）。
const FILE_NAME: &str = "mood-diary.json";
/// 单文件读取上限（64 KiB），防止异常大文件拖慢启动。
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// 最多保留最近 30 天记录。
const MAX_DAYS: usize = 30;

/// 4 档轻量每日心情枚举（零自由文本）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DailyMood {
    /// 元气满满。
    Energized,
    /// 安稳平静。
    Calm,
    /// 有点累了。
    Tired,
    /// 开心轻快。
    Happy,
}

impl DailyMood {
    /// 中文短名称。
    pub const fn label(self) -> &'static str {
        match self {
            Self::Energized => "元气",
            Self::Calm => "平静",
            Self::Tired => "累了",
            Self::Happy => "开心",
        }
    }

    /// 7 日心情微栏与菜单使用的紧凑符号。
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Energized => "✨",
            Self::Calm => "😌",
            Self::Tired => "☕",
            Self::Happy => "☀️",
        }
    }

    /// 按 `元气 -> 平静 -> 累了 -> 开心 -> 元气` 循环切换。
    pub const fn next(self) -> Self {
        match self {
            Self::Energized => Self::Calm,
            Self::Calm => Self::Tired,
            Self::Tired => Self::Happy,
            Self::Happy => Self::Energized,
        }
    }

    /// 打卡后猫咪说出的贴合该心情的简短暖心气泡。
    pub const fn cat_reply(self) -> &'static str {
        match self {
            Self::Energized => "元气满满的一天！今天也和你并肩加油喵✨",
            Self::Calm => "安安静静、节奏稳稳的，我就窝在旁边陪你😌",
            Self::Tired => "辛苦啦，累了就靠一会儿，喝口热茶歇歇眼睛☕",
            Self::Happy => "哇，开心传染给我啦！尾巴都要翘上天了喵☀️",
        }
    }
}

/// 本地脱敏每日心情记录表（最多 30 天，按 `YYYY-MM-DD` 升序）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoodDiary {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    entries: BTreeMap<String, DailyMood>,
}

fn default_version() -> u32 {
    SCHEMA_VERSION
}

impl Default for MoodDiary {
    fn default() -> Self {
        Self {
            version: SCHEMA_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

impl MoodDiary {
    /// 读取指定本地日期的已打卡心情。
    pub fn get(&self, day: LocalDay) -> Option<DailyMood> {
        self.entries.get(&day.dashed()).copied()
    }

    /// 已保存的记录条数。
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否尚无任何心情记录。
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 记录或覆盖指定日期的心情，并自动裁剪保留最近 30 天。
    pub fn set(&mut self, day: LocalDay, mood: DailyMood) {
        self.version = SCHEMA_VERSION;
        self.entries.insert(day.dashed(), mood);
        self.prune_to_recent_days();
    }

    /// 格式化以 `today` 为终点的紧凑 7 日心情微栏（如 `近7天心情：···✨😌☕☀️`）；7 天全空时返回 `None`。
    pub fn recent_7_day_mood_bar(&self, today: LocalDay) -> Option<String> {
        let end_epoch = today.epoch_days();
        let mut strip = String::new();
        let mut has_any = false;
        for offset in (0..7i64).rev() {
            let key = dashed_from_epoch_days(end_epoch - offset);
            if let Some(mood) = self.entries.get(&key) {
                strip.push_str(mood.symbol());
                has_any = true;
            } else {
                strip.push('·');
            }
        }
        has_any.then(|| format!("近7天心情：{strip}"))
    }

    fn prune_to_recent_days(&mut self) {
        self.entries.retain(|k, _| is_valid_ymd(k));
        while self.entries.len() > MAX_DAYS {
            let _ = self.entries.pop_first();
        }
    }
}

/// 返回默认心情日记持久化文件路径。
pub fn path(dirs: &AppDirs) -> PathBuf {
    dirs.shared_dir().join(FILE_NAME)
}

/// 从默认共享目录安全容错读取心情日记；缺失、符号链接、超限或损坏时回退空记录。
pub fn load(dirs: &AppDirs) -> MoodDiary {
    load_from(&path(dirs))
}

/// 从指定路径安全容错读取心情日记。
pub fn load_from(file: &Path) -> MoodDiary {
    let Ok(meta) = fs::symlink_metadata(file) else {
        return MoodDiary::default();
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return MoodDiary::default();
    }
    let Ok(bytes) = fs::read(file) else {
        return MoodDiary::default();
    };
    let mut diary = serde_json::from_slice::<MoodDiary>(&bytes)
        .ok()
        .filter(|d| d.version == SCHEMA_VERSION)
        .unwrap_or_default();
    diary.prune_to_recent_days();
    diary
}

/// 在默认共享目录下记录或覆盖指定日期的心情并原子落盘。
pub fn record(dirs: &AppDirs, day: LocalDay, mood: DailyMood) -> io::Result<MoodDiary> {
    record_at(&path(dirs), day, mood)
}

/// 在指定路径记录或覆盖指定日期的心情（拒绝符号链接，采用原子写盘）。
pub fn record_at(file: &Path, day: LocalDay, mood: DailyMood) -> io::Result<MoodDiary> {
    ensure_not_symlink(file)?;
    let mut diary = load_from(file);
    diary.set(day, mood);
    let bytes = serde_json::to_vec(&diary)
        .map_err(|e| io::Error::other(format!("序列化每日心情记录失败：{e}")))?;
    atomic_write(file, &bytes)?;
    Ok(diary)
}

fn ensure_not_symlink(file: &Path) -> io::Result<()> {
    match fs::symlink_metadata(file) {
        Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "拒绝操作指向符号链接的心情日记文件",
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn is_valid_ymd(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (
        raw[0..4].parse::<u32>(),
        raw[5..7].parse::<u32>(),
        raw[8..10].parse::<u32>(),
    ) else {
        return false;
    };
    y > 0 && (1..=12).contains(&m) && (1..=31).contains(&d)
}

/// 将自 `1970-01-01` 起的天数还原为 `YYYY-MM-DD`（Howard Hinnant `civil_from_days`）。
fn dashed_from_epoch_days(z: i64) -> String {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (if m <= 2 { y + 1 } else { y }).clamp(0, 9999);
    format!("{year:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_diary_file(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("voocat-mood-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join(FILE_NAME)
    }

    #[test]
    fn record_overwrite_prune_30_days_and_corrupt_fallback() {
        let file = temp_diary_file("crud");
        let day = LocalDay(20_261_220);

        // 1. 首次打卡与同日覆盖。
        let d1 = record_at(&file, day, DailyMood::Energized).unwrap();
        assert_eq!(d1.get(day), Some(DailyMood::Energized));
        let d2 = record_at(&file, day, DailyMood::Tired).unwrap();
        assert_eq!(d2.get(day), Some(DailyMood::Tired));
        assert_eq!(d2.len(), 1);
        assert_eq!(load_from(&file).get(day), Some(DailyMood::Tired));

        // 2. 连续写入 35 天，自动裁剪保留最近 30 天。
        let start_epoch = LocalDay(20_261_101).epoch_days();
        let mut latest = MoodDiary::default();
        for i in 0..35i64 {
            let ymd = dashed_from_epoch_days(start_epoch + i);
            let compact: u32 = ymd.replace('-', "").parse().unwrap();
            let mood = match i % 4 {
                0 => DailyMood::Energized,
                1 => DailyMood::Calm,
                2 => DailyMood::Tired,
                _ => DailyMood::Happy,
            };
            latest = record_at(&file, LocalDay(compact), mood).unwrap();
        }
        assert_eq!(latest.len(), 30);
        assert_eq!(latest.get(LocalDay(20_261_101)), None);
        assert!(load_from(&file).len() == 30);

        // 3. 损坏文件自动回退空记录不崩溃。
        fs::write(&file, b"{not-valid-json").unwrap();
        let fallback = load_from(&file);
        assert!(fallback.is_empty());
        assert_eq!(fallback.recent_7_day_mood_bar(day), None);

        let _ = fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn recent_7_day_bar_handles_month_and_year_boundaries() {
        let mut diary = MoodDiary::default();
        let today = LocalDay(20_270_103);
        assert_eq!(diary.recent_7_day_mood_bar(today), None);

        // 窗口为 2026-12-28..=2027-01-03：仅在 12-31、01-01、01-02、01-03 打卡。
        diary.set(LocalDay(20_261_231), DailyMood::Energized);
        diary.set(LocalDay(20_270_101), DailyMood::Calm);
        diary.set(LocalDay(20_270_102), DailyMood::Tired);
        diary.set(LocalDay(20_270_103), DailyMood::Happy);
        // 窗口外旧记录不计入。
        diary.set(LocalDay(20_261_227), DailyMood::Happy);

        assert_eq!(
            diary.recent_7_day_mood_bar(today).as_deref(),
            Some("近7天心情：···✨😌☕☀️")
        );
        assert_eq!(DailyMood::Energized.next(), DailyMood::Calm);
        assert_eq!(DailyMood::Happy.next(), DailyMood::Energized);
    }
}
