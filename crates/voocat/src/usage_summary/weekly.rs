//! 陪伴周报 / 猫咪小日记脱敏汇总（ID-60）：基于近 7 天类目专注记录与真实互动里程碑生成温暖猫味周报，绝不输出任何原始窗口标题、应用名或路径。

use serde::Serialize;
use whisker_core::{
    perceive::FocusSpan,
    time::{LocalDay, UnixMs, local_parts},
    world::MilestoneSnapshot,
};

use super::{CategoryShare, MS_PER_DAY, MS_PER_MINUTE, summarize_with_label};

/// 近 7 天脱敏专注活跃微条（仅含聚合分钟与活跃天数，零标题/应用名/路径）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FocusWeekBar {
    /// 从窗口最早一天到 `end_day` 的每日聚合分钟数（长度为 7）。
    pub daily_minutes: [u64; 7],
    /// 至少有 1 分钟专注记录的天数（0..=7）。
    pub active_days: u8,
    /// 窗口内总专注分钟数。
    pub total_minutes: u64,
    /// 紧凑可读的等宽微条文案（如 `一·二·三▂四▄五▆六█日▂（5天/170分）`）。
    pub bar_text: String,
}

/// 脱敏后的 7 天陪伴周报结构体（仅含聚合类目时长与互动里程碑，零标题/应用名/路径）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WeeklyRecap {
    pub days_label: String,
    pub total_minutes: u64,
    pub top_category: Option<String>,
    pub top_minutes: u64,
    pub work_minutes: u64,
    pub leisure_minutes: u64,
    pub categories: Vec<CategoryShare>,
    /// 本周最亮眼的一次互动里程碑描述（若有）。
    pub highlight: Option<String>,
    /// 7 天专注活跃微条（纯聚合数据，零敏感信息）。
    pub focus_week_bar: String,
    /// 近 7 天脱敏心情微栏（有记录时展示，无记录时为 `None` 不污染旧周报）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mood_week_bar: Option<String>,
    /// 温暖陪伴结语。
    pub closing: String,
    /// 可直接用于气泡展示的精简周报摘要。
    pub summary: String,
}

const WEEKDAY_LABELS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];
const BAR_BLOCKS: [char; 5] = ['·', '▂', '▄', '▆', '█'];

/// 构建以 `end_day` 结尾的 7 天脱敏专注活跃微条（支持跨天 span 精确拆分）。
pub fn build_focus_week_bar(
    spans: &[FocusSpan],
    end_day: LocalDay,
    offset_secs: i32,
) -> FocusWeekBar {
    let end_epoch = end_day.epoch_days();
    let start_epoch = end_epoch - 6;
    let mut daily_ms = [0u64; 7];

    for span in spans {
        let mut cursor = span.start.0;
        let end = span.end.0;
        if end <= cursor {
            continue;
        }
        while cursor < end {
            let (day, tod) = local_parts(UnixMs(cursor), offset_secs);
            let tod_ms = u64::from(tod.0) * 1000 + (cursor % 1000);
            let left_in_day = MS_PER_DAY.saturating_sub(tod_ms).max(1);
            let chunk = (end - cursor).min(left_in_day);
            let epoch = day.epoch_days();
            if (start_epoch..=end_epoch).contains(&epoch) {
                let idx = (epoch - start_epoch) as usize;
                daily_ms[idx] = daily_ms[idx].saturating_add(chunk);
            }
            cursor = cursor.saturating_add(chunk);
        }
    }

    let mut daily_minutes = [0u64; 7];
    let mut active_days = 0u8;
    let mut total_minutes = 0u64;
    let mut max_minutes = 0u64;
    for i in 0..7 {
        let mins = daily_ms[i] / MS_PER_MINUTE;
        daily_minutes[i] = mins;
        if mins > 0 {
            active_days += 1;
            total_minutes = total_minutes.saturating_add(mins);
            max_minutes = max_minutes.max(mins);
        }
    }

    let bar_text = if total_minutes == 0 {
        "本周专注：暂无记录，慢慢来".to_string()
    } else {
        let end_wd = i64::from(end_day.weekday()) - 1;
        let mut parts = String::new();
        for (i, &mins) in daily_minutes.iter().enumerate() {
            let wd_idx = (end_wd - (6 - i as i64)).rem_euclid(7) as usize;
            let ch = bar_char(mins, max_minutes);
            parts.push_str(WEEKDAY_LABELS[wd_idx]);
            parts.push(ch);
        }
        format!("{parts}（{active_days}天/{total_minutes}分）")
    };

    FocusWeekBar {
        daily_minutes,
        active_days,
        total_minutes,
        bar_text,
    }
}

fn bar_char(minutes: u64, max_minutes: u64) -> char {
    if minutes == 0 || max_minutes == 0 {
        return BAR_BLOCKS[0];
    }
    let level = (u128::from(minutes) * 4)
        .div_ceil(u128::from(max_minutes))
        .clamp(1, 4) as usize;
    BAR_BLOCKS[level]
}

/// 汇总最近 7 天脱敏焦点记录与运行期互动里程碑，产出陪伴周报结构（自动推导窗口末日）。
pub fn summarize_week(
    days_label: String,
    spans: &[FocusSpan],
    milestones: MilestoneSnapshot,
    offset_secs: i32,
) -> WeeklyRecap {
    let end_day = spans
        .iter()
        .filter(|s| s.end.0 > s.start.0)
        .map(|s| local_parts(UnixMs(s.end.0.saturating_sub(1)), offset_secs).0)
        .max()
        .unwrap_or(LocalDay(20_261_220));
    summarize_week_at(days_label, spans, milestones, end_day, offset_secs)
}

/// 按显式窗口末日 `end_day` 汇总最近 7 天脱敏焦点记录与互动里程碑，产出含专注活跃微条的周报。
pub fn summarize_week_at(
    days_label: String,
    spans: &[FocusSpan],
    milestones: MilestoneSnapshot,
    end_day: LocalDay,
    offset_secs: i32,
) -> WeeklyRecap {
    let base = summarize_with_label(days_label.clone(), spans, offset_secs);
    let highlight = pick_milestone_highlight(milestones);
    let focus_bar = build_focus_week_bar(spans, end_day, offset_secs);
    let closing = pick_closing(base.total_minutes, base.work_minutes, highlight.is_some());

    let mut recap = WeeklyRecap {
        days_label,
        total_minutes: base.total_minutes,
        top_category: base.top_category,
        top_minutes: base.top_minutes,
        work_minutes: base.work_minutes,
        leisure_minutes: base.leisure_minutes,
        categories: base.categories,
        highlight,
        focus_week_bar: focus_bar.bar_text,
        mood_week_bar: None,
        closing,
        summary: String::new(),
    };
    recap.summary = format_weekly_recap(&recap);
    recap
}

/// 将 `WeeklyRecap` 格式化为适配气泡长度的温暖猫咪周报文案（纯脱敏，绝不含标题、应用名或路径）。
pub fn format_weekly_recap(recap: &WeeklyRecap) -> String {
    let base = if recap.total_minutes == 0 {
        match recap.highlight.as_deref() {
            Some(hl) => format!(
                "{}电脑用得不多，不过一起{hl}。{}",
                recap.days_label, recap.closing
            ),
            None => format!(
                "{}还没记到专注时长，下周继续守在你手边喵。",
                recap.days_label
            ),
        }
    } else {
        let total = format_duration(recap.total_minutes);
        let top_part = match &recap.top_category {
            Some(cat) if recap.top_minutes > 0 => format!("（主攻{cat}）"),
            _ => String::new(),
        };
        let hl_part = match recap.highlight.as_deref() {
            Some(hl) => format!("，还{hl}"),
            None => String::new(),
        };
        let bar_part = if recap.focus_week_bar.is_empty() {
            String::new()
        } else {
            format!(" {}", recap.focus_week_bar)
        };
        format!(
            "{}相伴{total}{top_part}{hl_part}{bar_part}。{}",
            recap.days_label, recap.closing
        )
    };
    match recap.mood_week_bar.as_deref().map(str::trim) {
        Some(bar) if !bar.is_empty() => format!("{base}\n{bar}"),
        _ => base,
    }
}

/// 生成脱敏后的今日猫步数短句（纯数值，绝不含原始窗口标题、应用名或路径）；零步零跳时返回 `None`。
pub fn format_pedometer_highlight(steps_today: u32, window_jumps_today: u32) -> Option<String> {
    if steps_today == 0 && window_jumps_today == 0 {
        None
    } else {
        Some(format!(
            "今天巡逻了 {steps_today} 步、跳窗 {window_jumps_today} 次。"
        ))
    }
}

/// 生成脱敏后的桌面小花盆浇水高光短句；零浇水时返回 `None`，不影响旧周报输出。
pub fn format_plant_highlight(waterings: u16) -> Option<String> {
    if waterings == 0 {
        None
    } else {
        Some(format!("给小花盆浇了 {waterings} 次水。"))
    }
}

impl WeeklyRecap {
    /// 附加近 7 天脱敏心情微栏并同步刷新 `summary`；传入 `None` 或空串时保持原周报不变。
    pub fn with_mood_bar(mut self, bar: Option<String>) -> Self {
        self.mood_week_bar = bar.filter(|s| !s.trim().is_empty());
        self.summary = format_weekly_recap(&self);
        self
    }

    /// 生成脱敏后的今日猫步数短句供周报气泡附加（零标题/应用名/路径）。
    pub fn pedometer_highlight(steps_today: u32, window_jumps_today: u32) -> Option<String> {
        format_pedometer_highlight(steps_today, window_jumps_today)
    }

    /// 生成脱敏后的桌面小花盆浇水高光短句供周报气泡附加；零浇水时返回 `None`。
    pub fn plant_highlight(waterings: u16) -> Option<String> {
        format_plant_highlight(waterings)
    }
}

fn pick_milestone_highlight(m: MilestoneSnapshot) -> Option<String> {
    let candidates: [(u64, String); 10] = [
        (
            u64::from(m.pomodoro_completed),
            format!("完成{}轮番茄", m.pomodoro_completed),
        ),
        (m.drink_checkins, format!("喝水打卡{}次", m.drink_checkins)),
        (m.todo_clears, format!("便签全清{}次", m.todo_clears)),
        (
            u64::from(m.treats_fed),
            format!("吃了{}次零食", m.treats_fed),
        ),
        (
            u64::from(m.purr_sessions),
            format!("呼噜了{}次", m.purr_sessions),
        ),
        (
            u64::from(m.laser_catches),
            format!("扑中{}次红点", m.laser_catches),
        ),
        (
            u64::from(m.sunbath_sessions),
            format!("晒太阳{}次", m.sunbath_sessions),
        ),
        (
            u64::from(m.scratch_sessions),
            format!("挠抓板{}次", m.scratch_sessions),
        ),
        (u64::from(m.yarn_bats), format!("拍毛线球{}下", m.yarn_bats)),
        (
            u64::from(m.peek_box_swats),
            format!("纸箱探爪{}次", m.peek_box_swats),
        ),
    ];
    candidates
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .max_by_key(|(count, _)| *count)
        .map(|(_, text)| text)
}

fn pick_closing(total_minutes: u64, work_minutes: u64, has_highlight: bool) -> String {
    if work_minutes >= 600 {
        "辛苦啦，记得多歇会儿喵！".to_string()
    } else if total_minutes >= 180 {
        "节奏稳稳的，下周继续喵！".to_string()
    } else if has_highlight {
        "有你陪着真开心喵！".to_string()
    } else {
        "我会一直守在桌角陪你喵。".to_string()
    }
}

fn format_duration(minutes: u64) -> String {
    if minutes < 60 {
        format!("{minutes}分钟")
    } else if minutes.is_multiple_of(60) {
        format!("{}小时", minutes / 60)
    } else {
        format!("{}小时{}分", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whisker_core::{apps::Category, time::UnixMs};

    #[test]
    fn weekly_recap_aggregates_and_never_leaks_raw_titles_apps_or_paths() {
        let base = 1_766_102_400_000u64;
        let spans = vec![
            FocusSpan {
                app: "SecretBank.exe".into(),
                category: Category::Work,
                title: "机密合同-2026-C:\\Users\\Alice\\vault\\deal.pdf".into(),
                start: UnixMs(base),
                end: UnixMs(base + 125 * 60_000),
            },
            FocusSpan {
                app: "PrivateReader.exe".into(),
                category: Category::Reading,
                title: "内部财报密码本.docx".into(),
                start: UnixMs(base + 200 * 60_000),
                end: UnixMs(base + 245 * 60_000),
            },
        ];
        let milestones = MilestoneSnapshot {
            pomodoro_completed: 4,
            treats_fed: 2,
            sunbath_sessions: 1,
            ..MilestoneSnapshot::default()
        };

        let recap = summarize_week("近7天".into(), &spans, milestones, 8 * 3600);
        assert_eq!(recap.total_minutes, 170);
        assert_eq!(recap.top_category.as_deref(), Some("工作"));
        assert_eq!(recap.top_minutes, 125);
        assert!(recap.highlight.as_deref().unwrap().contains("4轮番茄"));

        let text = format_weekly_recap(&recap);
        assert!(text.contains("2小时50分"), "{text}");
        assert!(text.contains("工作"), "{text}");
        assert!(text.contains("4轮番茄"), "{text}");

        // 隐私红线断言：任何原始应用名、窗口标题、路径片段均不得泄露。
        let serialized = serde_json::to_string(&recap).unwrap();
        for forbidden in [
            "SecretBank",
            "PrivateReader",
            "机密合同",
            "Alice",
            "vault",
            "deal.pdf",
            "财报密码本",
        ] {
            assert!(
                !text.contains(forbidden),
                "周报文案泄露了 {forbidden}：{text}"
            );
            assert!(
                !serialized.contains(forbidden),
                "周报结构体泄露了 {forbidden}：{serialized}"
            );
        }
    }

    #[test]
    fn empty_weekly_recap_handles_zero_spans_gracefully() {
        let empty = summarize_week("近7天".into(), &[], MilestoneSnapshot::default(), 8 * 3600);
        assert_eq!(empty.total_minutes, 0);
        assert!(empty.top_category.is_none());
        let text = format_weekly_recap(&empty);
        assert!(text.contains("还没记到专注时长"), "{text}");

        let with_ms = summarize_week(
            "近7天".into(),
            &[],
            MilestoneSnapshot {
                treats_fed: 3,
                ..MilestoneSnapshot::default()
            },
            8 * 3600,
        );
        assert!(format_weekly_recap(&with_ms).contains("3次零食"));
        let with_drink = summarize_week(
            "近7天".into(),
            &[],
            MilestoneSnapshot {
                drink_checkins: 5,
                ..MilestoneSnapshot::default()
            },
            8 * 3600,
        );
        assert!(format_weekly_recap(&with_drink).contains("喝水打卡5次"));
        let with_todo = summarize_week(
            "近7天".into(),
            &[],
            MilestoneSnapshot {
                todo_clears: 2,
                ..MilestoneSnapshot::default()
            },
            8 * 3600,
        );
        assert!(format_weekly_recap(&with_todo).contains("便签全清2次"));
        assert!(WeeklyRecap::pedometer_highlight(0, 0).is_none());
        let pedo = WeeklyRecap::pedometer_highlight(128, 3).unwrap();
        assert_eq!(pedo, "今天巡逻了 128 步、跳窗 3 次。");
        assert!(WeeklyRecap::plant_highlight(0).is_none());
        assert_eq!(
            WeeklyRecap::plant_highlight(4).as_deref(),
            Some("给小花盆浇了 4 次水。")
        );

        // 无心情记录时不污染旧输出，有心情记录时展示一行脱敏 7 日心情亮点。
        let plain = format_weekly_recap(&empty);
        assert!(!plain.contains("近7天心情"));
        let with_mood = empty
            .clone()
            .with_mood_bar(Some("近7天心情：···✨😌☕☀️".into()));
        assert_eq!(
            with_mood.summary,
            format!("{plain}\n近7天心情：···✨😌☕☀️")
        );
    }
}
