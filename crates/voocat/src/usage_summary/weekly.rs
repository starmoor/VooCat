//! 陪伴周报 / 猫咪小日记脱敏汇总（ID-60）：基于近 7 天类目专注记录与真实互动里程碑生成温暖猫味周报，绝不输出任何原始窗口标题、应用名或路径。

use serde::Serialize;
use whisker_core::{perceive::FocusSpan, world::MilestoneSnapshot};

use super::{CategoryShare, summarize_with_label};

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
    /// 温暖陪伴结语。
    pub closing: String,
    /// 可直接用于气泡展示的精简周报摘要。
    pub summary: String,
}

/// 汇总最近 7 天脱敏焦点记录与运行期互动里程碑，产出陪伴周报结构。
pub fn summarize_week(
    days_label: String,
    spans: &[FocusSpan],
    milestones: MilestoneSnapshot,
    offset_secs: i32,
) -> WeeklyRecap {
    let base = summarize_with_label(days_label.clone(), spans, offset_secs);
    let highlight = pick_milestone_highlight(milestones);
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
        closing,
        summary: String::new(),
    };
    recap.summary = format_weekly_recap(&recap);
    recap
}

/// 将 `WeeklyRecap` 格式化为适配气泡长度的温暖猫咪周报文案（纯脱敏，绝不含标题、应用名或路径）。
pub fn format_weekly_recap(recap: &WeeklyRecap) -> String {
    if recap.total_minutes == 0 {
        return match recap.highlight.as_deref() {
            Some(hl) => format!(
                "{}电脑用得不多，不过一起{hl}。{}",
                recap.days_label, recap.closing
            ),
            None => format!(
                "{}还没记到专注时长，下周继续守在你手边喵。",
                recap.days_label
            ),
        };
    }
    let total = format_duration(recap.total_minutes);
    let top_part = match &recap.top_category {
        Some(cat) if recap.top_minutes > 0 => format!("（主攻{cat}）"),
        _ => String::new(),
    };
    let hl_part = match recap.highlight.as_deref() {
        Some(hl) => format!("，还{hl}"),
        None => String::new(),
    };
    format!(
        "{}相伴{total}{top_part}{hl_part}。{}",
        recap.days_label, recap.closing
    )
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

impl WeeklyRecap {
    /// 生成脱敏后的今日猫步数短句供周报气泡附加（零标题/应用名/路径）。
    pub fn pedometer_highlight(steps_today: u32, window_jumps_today: u32) -> Option<String> {
        format_pedometer_highlight(steps_today, window_jumps_today)
    }
}

fn pick_milestone_highlight(m: MilestoneSnapshot) -> Option<String> {
    let candidates: [(u32, String); 8] = [
        (
            m.pomodoro_completed,
            format!("完成{}轮番茄", m.pomodoro_completed),
        ),
        (m.treats_fed, format!("吃了{}次零食", m.treats_fed)),
        (m.purr_sessions, format!("呼噜了{}次", m.purr_sessions)),
        (m.laser_catches, format!("扑中{}次红点", m.laser_catches)),
        (
            m.sunbath_sessions,
            format!("晒太阳{}次", m.sunbath_sessions),
        ),
        (
            m.scratch_sessions,
            format!("挠抓板{}次", m.scratch_sessions),
        ),
        (m.yarn_bats, format!("拍毛线球{}下", m.yarn_bats)),
        (m.peek_box_swats, format!("纸箱探爪{}次", m.peek_box_swats)),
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
        assert!(WeeklyRecap::pedometer_highlight(0, 0).is_none());
        let pedo = WeeklyRecap::pedometer_highlight(128, 3).unwrap();
        assert_eq!(pedo, "今天巡逻了 128 步、跳窗 3 次。");
    }
}
