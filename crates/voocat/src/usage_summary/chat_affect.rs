//! 对话显著情绪波动的脱敏本地记录与每日/近 7 天回顾摘要（ID-86）。
//! 隐私红线：仅存储 `YYYY-MM-DD` 与三元情绪触发次数，绝不记录任何对话正文、窗口标题、应用名或路径。

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use whisker_core::{affect::AffectChannel, paths::AppDirs, time::LocalDay};

use crate::settings::atomic_write;

/// 持久化格式版本号。
const SCHEMA_VERSION: u32 = 1;
/// 持久化文件名（保存在 `shared` 目录下，供多实例共享）。
const FILE_NAME: &str = "chat-affect.json";
/// 单文件读取上限（64 KiB），防止异常大文件拖慢启动。
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// 最多保留最近 30 天记录。
const MAX_DAYS: usize = 30;
/// 记入回顾日志的显著情绪脉冲阈值（低于此值视为轻微日常起伏，不写盘）。
pub const SIGNIFICANT_INTENSITY: f32 = 0.30;

/// 单日对话显著情绪波动计数（纯数值，零自由文本）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayAffectCounts {
    #[serde(default)]
    pub joy: u16,
    #[serde(default)]
    pub fear: u16,
    #[serde(default)]
    pub anger: u16,
}

impl DayAffectCounts {
    pub fn total(self) -> u32 {
        u32::from(self.joy) + u32::from(self.fear) + u32::from(self.anger)
    }

    pub fn add(&mut self, channel: AffectChannel) {
        match channel {
            AffectChannel::Joy => self.joy = self.joy.saturating_add(1),
            AffectChannel::Fear => self.fear = self.fear.saturating_add(1),
            AffectChannel::Anger => self.anger = self.anger.saturating_add(1),
        }
    }

    fn merge(&mut self, other: Self) {
        self.joy = self.joy.saturating_add(other.joy);
        self.fear = self.fear.saturating_add(other.fear);
        self.anger = self.anger.saturating_add(other.anger);
    }

    fn parts_text(self) -> Option<String> {
        let mut parts = Vec::new();
        if self.joy > 0 {
            parts.push(format!("开心 {} 次", self.joy));
        }
        if self.fear > 0 {
            parts.push(format!("受惊 {} 次", self.fear));
        }
        if self.anger > 0 {
            parts.push(format!("炸毛 {} 次", self.anger));
        }
        (!parts.is_empty()).then(|| parts.join("、"))
    }
}

/// 本地脱敏对话情绪波动日志（最多 30 天，按 `YYYY-MM-DD` 升序）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatAffectLog {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    entries: BTreeMap<String, DayAffectCounts>,
}

fn default_version() -> u32 {
    SCHEMA_VERSION
}

impl Default for ChatAffectLog {
    fn default() -> Self {
        Self {
            version: SCHEMA_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

impl ChatAffectLog {
    /// 读取指定本地日期的显著情绪计数。
    pub fn get(&self, day: LocalDay) -> DayAffectCounts {
        self.entries.get(&day.dashed()).copied().unwrap_or_default()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 记入一次显著对话情绪波动，并自动裁剪保留最近 30 天。
    pub fn record_channel(&mut self, day: LocalDay, channel: AffectChannel) {
        self.version = SCHEMA_VERSION;
        self.entries.entry(day.dashed()).or_default().add(channel);
        self.prune_to_recent_days();
    }

    /// 生成今日对话情绪波动短句；今日无记录时返回 `None`，不影响既有今日回顾文案。
    pub fn today_highlight(&self, today: LocalDay) -> Option<String> {
        self.get(today)
            .parts_text()
            .map(|parts| format!("今天聊出{parts}。"))
    }

    /// 生成以 `today` 为终点的近 7 天对话情绪波动短句；7 天无记录时返回 `None`。
    pub fn recent_7_day_highlight(&self, today: LocalDay) -> Option<String> {
        let end_epoch = today.epoch_days();
        let mut sum = DayAffectCounts::default();
        for offset in 0..7i64 {
            let key = dashed_from_epoch_days(end_epoch - offset);
            if let Some(&counts) = self.entries.get(&key) {
                sum.merge(counts);
            }
        }
        sum.parts_text()
            .map(|parts| format!("近7天聊出情绪：{parts}。"))
    }

    fn prune_to_recent_days(&mut self) {
        self.entries.retain(|k, v| is_valid_ymd(k) && v.total() > 0);
        while self.entries.len() > MAX_DAYS {
            let _ = self.entries.pop_first();
        }
    }
}

/// 返回默认对话情绪日志持久化文件路径。
pub fn path(dirs: &AppDirs) -> PathBuf {
    dirs.shared_dir().join(FILE_NAME)
}

/// 从默认共享目录安全容错读取对话情绪日志；缺失、符号链接、超限或损坏时回退空记录。
pub fn load(dirs: &AppDirs) -> ChatAffectLog {
    load_from(&path(dirs))
}

/// 从指定路径安全容错读取对话情绪日志。
pub fn load_from(file: &Path) -> ChatAffectLog {
    let Ok(meta) = fs::symlink_metadata(file) else {
        return ChatAffectLog::default();
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return ChatAffectLog::default();
    }
    let Ok(bytes) = fs::read(file) else {
        return ChatAffectLog::default();
    };
    let mut log = serde_json::from_slice::<ChatAffectLog>(&bytes)
        .ok()
        .filter(|l| l.version == SCHEMA_VERSION)
        .unwrap_or_default();
    log.prune_to_recent_days();
    log
}

/// 在默认共享目录下记录一次显著对话情绪波动并原子落盘。
pub fn record(dirs: &AppDirs, day: LocalDay, channel: AffectChannel) -> io::Result<ChatAffectLog> {
    record_at(&path(dirs), day, channel)
}

/// 在指定路径记录一次显著对话情绪波动（拒绝符号链接，采用原子写盘）。
pub fn record_at(file: &Path, day: LocalDay, channel: AffectChannel) -> io::Result<ChatAffectLog> {
    ensure_not_symlink(file)?;
    let mut log = load_from(file);
    log.record_channel(day, channel);
    let bytes = serde_json::to_vec(&log)
        .map_err(|e| io::Error::other(format!("序列化对话情绪记录失败：{e}")))?;
    atomic_write(file, &bytes)?;
    Ok(log)
}

fn ensure_not_symlink(file: &Path) -> io::Result<()> {
    match fs::symlink_metadata(file) {
        Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "拒绝操作指向符号链接的对话情绪日志文件",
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

    fn temp_file(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("voocat-chat-affect-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join(FILE_NAME)
    }

    #[test]
    fn record_prune_and_corrupt_fallback() {
        let file = temp_file("crud");
        let day = LocalDay(20_261_220);

        assert_eq!(load_from(&file).today_highlight(day), None);
        record_at(&file, day, AffectChannel::Joy).unwrap();
        record_at(&file, day, AffectChannel::Joy).unwrap();
        record_at(&file, day, AffectChannel::Anger).unwrap();

        let loaded = load_from(&file);
        assert_eq!(
            loaded.get(day),
            DayAffectCounts {
                joy: 2,
                fear: 0,
                anger: 1,
            }
        );
        assert_eq!(
            loaded.today_highlight(day).as_deref(),
            Some("今天聊出开心 2 次、炸毛 1 次。")
        );

        // 连续写入 35 天，自动裁剪保留最近 30 天。
        let start_epoch = LocalDay(20_261_101).epoch_days();
        let mut latest = ChatAffectLog::default();
        for i in 0..35i64 {
            let ymd = dashed_from_epoch_days(start_epoch + i);
            let compact: u32 = ymd.replace('-', "").parse().unwrap();
            latest = record_at(&file, LocalDay(compact), AffectChannel::Joy).unwrap();
        }
        assert_eq!(latest.len(), 30);
        assert_eq!(latest.get(LocalDay(20_261_101)).total(), 0);

        // 损坏文件自动回退空记录不崩溃。
        fs::write(&file, b"{corrupt").unwrap();
        assert_eq!(load_from(&file).today_highlight(day), None);

        let _ = fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn recent_7_day_highlight_handles_year_boundary() {
        let mut log = ChatAffectLog::default();
        let today = LocalDay(20_270_103);
        assert_eq!(log.recent_7_day_highlight(today), None);

        // 窗口为 2026-12-28..=2027-01-03；12-27 窗口外不计入。
        log.record_channel(LocalDay(20_261_227), AffectChannel::Fear);
        log.record_channel(LocalDay(20_261_231), AffectChannel::Joy);
        log.record_channel(LocalDay(20_270_102), AffectChannel::Joy);
        log.record_channel(LocalDay(20_270_103), AffectChannel::Anger);

        assert_eq!(
            log.recent_7_day_highlight(today).as_deref(),
            Some("近7天聊出情绪：开心 2 次、炸毛 1 次。")
        );
    }
}
