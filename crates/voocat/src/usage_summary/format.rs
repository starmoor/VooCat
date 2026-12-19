//! 每日使用回顾小结的文案生成、终端格式化与脱敏 LLM 事实摘要拼装。

use whisker_core::world::fit_speech;

use super::DailyRecap;

const LATE_NIGHT_HEAVY_MINUTES: u64 = 45;
const HEAVY_WORK_MINUTES: u64 = 240;
const HEAVY_STREAK_MINUTES: u64 = 120;
const LEISURE_DOMINANT_MINUTES: u64 = 45;
const LIGHT_DAY_MINUTES: u64 = 45;

/// 生成给大模型口吻润色用的脱敏事实摘要（仅日期、类目与分钟数，零标题/路径）。
pub fn llm_fact_brief(recap: &DailyRecap) -> String {
    if recap.total_minutes == 0 {
        return format!("日期：{}；总活跃：0 分钟；无有效使用记录。", recap.date);
    }
    let cats: Vec<String> = recap
        .categories
        .iter()
        .map(|c| format!("{} {}分钟({}%)", c.category, c.minutes, c.ratio_pct))
        .collect();
    format!(
        "日期：{}；总活跃：{}分钟；工作：{}分钟；休闲：{}分钟；最长连续工作：{}分钟；深夜活跃：{}分钟；类目分布：{}。",
        recap.date,
        recap.total_minutes,
        recap.work_minutes,
        recap.leisure_minutes,
        recap.longest_work_streak_minutes,
        recap.late_night_minutes,
        cats.join("、")
    )
}

/// 生成终端可读的 `voocat usage --summary` 文本输出。
pub fn format_recap_text(recap: &DailyRecap) -> String {
    if recap.total_minutes == 0 {
        return format!(
            "{} 小结：{}\n总计 0 分钟，暂无使用记录。",
            recap.date, recap.headline
        );
    }
    let cats: Vec<String> = recap
        .categories
        .iter()
        .map(|c| {
            format!(
                "{} {}（{}%）",
                c.category,
                format_minutes(c.minutes),
                c.ratio_pct
            )
        })
        .collect();
    format!(
        "{} 小结：{}\n总计 {}（工作 {}，最长连续工作 {}，深夜 {}）。类目：{}",
        recap.date,
        recap.headline,
        format_minutes(recap.total_minutes),
        format_minutes(recap.work_minutes),
        format_minutes(recap.longest_work_streak_minutes),
        format_minutes(recap.late_night_minutes),
        cats.join("，")
    )
}

pub(super) fn build_headline(
    total_minutes: u64,
    work_minutes: u64,
    leisure_minutes: u64,
    late_night_minutes: u64,
    longest_work_streak_minutes: u64,
    top_category: Option<&str>,
    top_minutes: u64,
) -> String {
    let raw = if total_minutes == 0 {
        "今天还没怎么碰电脑，我也跟着安安静静打了个盹。".to_string()
    } else if late_night_minutes >= LATE_NIGHT_HEAVY_MINUTES {
        format!(
            "深夜还在电脑前忙了 {}，别熬太晚，早点去睡吧。",
            format_minutes(late_night_minutes)
        )
    } else if work_minutes >= HEAVY_WORK_MINUTES
        || longest_work_streak_minutes >= HEAVY_STREAK_MINUTES
    {
        if longest_work_streak_minutes >= HEAVY_STREAK_MINUTES {
            format!(
                "今天连着忙了 {}，工作共 {}，伸个懒腰歇会儿吧。",
                format_minutes(longest_work_streak_minutes),
                format_minutes(work_minutes)
            )
        } else {
            format!(
                "今天闷头忙了 {}，辛苦啦，伸个懒腰歇会儿吧。",
                format_minutes(work_minutes)
            )
        }
    } else if leisure_minutes > work_minutes && leisure_minutes >= LEISURE_DOMINANT_MINUTES {
        let top = top_category.unwrap_or("放松");
        format!(
            "今天多半在{}，一共 {}，过得挺惬意嘛。",
            top,
            format_minutes(top_minutes.max(leisure_minutes))
        )
    } else if total_minutes < LIGHT_DAY_MINUTES {
        format!(
            "今天只零星用了 {} 电脑，轻松摸鱼的一天。",
            format_minutes(total_minutes)
        )
    } else {
        let top = top_category.unwrap_or("电脑");
        format!(
            "今天一共用了 {}，主要是{}，节奏挺稳的。",
            format_minutes(total_minutes),
            top
        )
    };
    fit_speech(&raw)
}

fn format_minutes(minutes: u64) -> String {
    if minutes < 60 {
        format!("{minutes} 分钟")
    } else if minutes.is_multiple_of(60) {
        format!("{} 小时", minutes / 60)
    } else {
        format!("{} 小时 {} 分钟", minutes / 60, minutes % 60)
    }
}
