//! 每日使用回顾小结：按类目聚合焦点时段、产出克制自然的猫味规则小结，并提供脱敏后的 LLM 事实摘要。
//! 隐私红线：本模块绝不读取、存储或输出任何原始窗口标题、应用名或可执行文件路径。

use std::collections::HashMap;

use serde::Serialize;
use whisker_core::{
    apps::Category,
    perceive::FocusSpan,
    time::{LocalDay, local_parts},
    world::fit_speech,
};

const MS_PER_MINUTE: u64 = 60_000;
const MS_PER_HOUR: u64 = 60 * MS_PER_MINUTE;
const MS_PER_DAY: u64 = 24 * MS_PER_HOUR;
/// 连续工作判定容忍的短暂切换间隔（5 分钟）。
const WORK_STREAK_GAP_MS: u64 = 5 * MS_PER_MINUTE;
/// 深夜界定：本地时间 23:00–05:00（每日共 6 小时）。
const LATE_NIGHT_END_MS: u64 = 5 * MS_PER_HOUR;
const LATE_NIGHT_START_MS: u64 = 23 * MS_PER_HOUR;
const LATE_NIGHT_PER_DAY_MS: u64 = 6 * MS_PER_HOUR;

const LATE_NIGHT_HEAVY_MINUTES: u64 = 45;
const HEAVY_WORK_MINUTES: u64 = 240;
const HEAVY_STREAK_MINUTES: u64 = 120;
const LEISURE_DOMINANT_MINUTES: u64 = 45;
const LIGHT_DAY_MINUTES: u64 = 45;

/// 单个类目的聚合分钟数与占比（仅类目标签，不含任何窗口或应用标识）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategoryShare {
    pub category: String,
    pub minutes: u64,
    pub ratio_pct: u8,
}

/// 脱敏后的每日（或时间段）使用回顾小结。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DailyRecap {
    pub date: String,
    pub total_minutes: u64,
    pub top_category: Option<String>,
    pub top_minutes: u64,
    pub work_minutes: u64,
    pub leisure_minutes: u64,
    pub late_night_minutes: u64,
    pub longest_work_streak_minutes: u64,
    pub categories: Vec<CategoryShare>,
    pub headline: String,
}

/// 汇总某一本地日的使用回顾。`offset_secs` 为该日所用的本地时区偏移（秒）。
pub fn summarize_day(day: LocalDay, spans: &[FocusSpan], offset_secs: i32) -> DailyRecap {
    summarize_with_label(day.dashed(), spans, offset_secs)
}

/// 汇总任意日期标签（单日或连续多日）的使用回顾。
pub fn summarize_with_label(
    date_label: String,
    spans: &[FocusSpan],
    offset_secs: i32,
) -> DailyRecap {
    let mut total_ms = 0u64;
    let mut work_ms = 0u64;
    let mut leisure_ms = 0u64;
    let mut late_ms = 0u64;
    let mut by_cat: HashMap<Category, u64> = HashMap::new();

    for span in spans {
        let ms = span.duration_ms();
        if ms == 0 {
            continue;
        }
        total_ms = total_ms.saturating_add(ms);
        if span.category.is_work() {
            work_ms = work_ms.saturating_add(ms);
        }
        if is_leisure(span.category) {
            leisure_ms = leisure_ms.saturating_add(ms);
        }
        late_ms = late_ms.saturating_add(late_night_overlap_ms(span, offset_secs));
        let entry = by_cat.entry(span.category).or_default();
        *entry = entry.saturating_add(ms);
    }

    let mut ranked: Vec<(Category, u64)> = by_cat.into_iter().collect();
    ranked.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| category_rank(a.0).cmp(&category_rank(b.0)))
    });

    let categories: Vec<CategoryShare> = ranked
        .iter()
        .map(|&(cat, ms)| CategoryShare {
            category: cat.label().to_string(),
            minutes: ms / MS_PER_MINUTE,
            ratio_pct: ratio_pct(ms, total_ms),
        })
        .collect();

    let total_minutes = total_ms / MS_PER_MINUTE;
    let work_minutes = work_ms / MS_PER_MINUTE;
    let leisure_minutes = leisure_ms / MS_PER_MINUTE;
    let late_night_minutes = late_ms / MS_PER_MINUTE;
    let longest_work_streak_minutes = longest_work_streak_ms(spans) / MS_PER_MINUTE;

    let (top_category, top_minutes) = categories
        .first()
        .map(|c| (Some(c.category.clone()), c.minutes))
        .unwrap_or((None, 0));

    let headline = build_headline(
        total_minutes,
        work_minutes,
        leisure_minutes,
        late_night_minutes,
        longest_work_streak_minutes,
        top_category.as_deref(),
        top_minutes,
    );

    DailyRecap {
        date: date_label,
        total_minutes,
        top_category,
        top_minutes,
        work_minutes,
        leisure_minutes,
        late_night_minutes,
        longest_work_streak_minutes,
        categories,
        headline,
    }
}

/// 生成给未来大模型口吻润色用的脱敏事实摘要（仅日期、类目与分钟数，零标题/路径）。
#[allow(dead_code)]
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

fn is_leisure(category: Category) -> bool {
    matches!(category, Category::Media | Category::Game)
}

/// 同分钟数时的稳定排序权重，避免 HashMap 迭代顺序导致结果抖动。
fn category_rank(category: Category) -> u8 {
    match category {
        Category::Work => 0,
        Category::Reading => 1,
        Category::Comms => 2,
        Category::Browser => 3,
        Category::Media => 4,
        Category::Game => 5,
        Category::System => 6,
        Category::Other => 7,
    }
}

fn ratio_pct(part: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    let pct = (u128::from(part) * 100 + u128::from(total) / 2) / u128::from(total);
    pct.min(100) as u8
}

/// 计算单条时段与本地深夜窗口（23:00–05:00）的重叠毫秒数。
fn late_night_overlap_ms(span: &FocusSpan, offset_secs: i32) -> u64 {
    let dur = span.duration_ms();
    if dur == 0 {
        return 0;
    }
    let (_, tod) = local_parts(span.start, offset_secs);
    let mut cursor = u64::from(tod.0) * 1000 + (span.start.0 % 1000);
    let full_days = dur / MS_PER_DAY;
    let mut remaining = dur % MS_PER_DAY;
    let mut acc = full_days.saturating_mul(LATE_NIGHT_PER_DAY_MS);

    while remaining > 0 {
        let day_left = MS_PER_DAY.saturating_sub(cursor);
        let chunk = remaining.min(day_left);
        let seg_end = cursor + chunk;
        acc = acc.saturating_add(interval_overlap(cursor, seg_end, 0, LATE_NIGHT_END_MS));
        acc = acc.saturating_add(interval_overlap(
            cursor,
            seg_end,
            LATE_NIGHT_START_MS,
            MS_PER_DAY,
        ));
        remaining -= chunk;
        cursor = 0;
    }
    acc
}

fn interval_overlap(a_start: u64, a_end: u64, b_start: u64, b_end: u64) -> u64 {
    let start = a_start.max(b_start);
    let end = a_end.min(b_end);
    end.saturating_sub(start)
}

/// 合并间隔不超过 5 分钟的连续工作时段，返回最长一段的毫秒数。
fn longest_work_streak_ms(spans: &[FocusSpan]) -> u64 {
    let mut intervals: Vec<(u64, u64)> = spans
        .iter()
        .filter(|s| s.category.is_work() && s.end.0 > s.start.0)
        .map(|s| (s.start.0, s.end.0))
        .collect();
    if intervals.is_empty() {
        return 0;
    }
    intervals.sort_unstable();
    let mut best = 0u64;
    let mut cur_start = intervals[0].0;
    let mut cur_end = intervals[0].1;
    for &(start, end) in &intervals[1..] {
        if start <= cur_end.saturating_add(WORK_STREAK_GAP_MS) {
            cur_end = cur_end.max(end);
        } else {
            best = best.max(cur_end.saturating_sub(cur_start));
            cur_start = start;
            cur_end = end;
        }
    }
    best.max(cur_end.saturating_sub(cur_start))
}

fn build_headline(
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

#[cfg(test)]
mod tests;
