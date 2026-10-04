//! 使用记录的汇总：把一天的焦点时段按类目与软件加总，给 status、提醒与认知识别用。

use std::collections::HashMap;

use crate::{apps::Category, perceive::FocusSpan};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryTime {
    pub category: Category,
    pub ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppTime {
    pub app: String,
    pub ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Summary {
    /// 有焦点记录的总时长。
    pub focused_ms: u64,
    pub work_ms: u64,
    pub by_category: Vec<CategoryTime>,
    pub by_app: Vec<AppTime>,
    /// 时段条数。
    pub spans: u32,
}

/// 把时段加总。各类目与各软件按时长降序。
pub fn summarize<'a>(spans: impl IntoIterator<Item = &'a FocusSpan>) -> Summary {
    let mut summary = Summary::default();
    let mut categories: HashMap<Category, u64> = HashMap::new();
    let mut apps: HashMap<String, u64> = HashMap::new();
    for span in spans {
        let ms = span.duration_ms();
        summary.focused_ms = summary.focused_ms.saturating_add(ms);
        if span.category.is_work() {
            summary.work_ms = summary.work_ms.saturating_add(ms);
        }
        let cat_total = categories.entry(span.category).or_default();
        *cat_total = cat_total.saturating_add(ms);
        if let Some(app_total) = apps.get_mut(&span.app) {
            *app_total = app_total.saturating_add(ms);
        } else {
            apps.insert(span.app.clone(), ms);
        }
        summary.spans = summary.spans.saturating_add(1);
    }
    summary.by_category = categories
        .into_iter()
        .map(|(category, ms)| CategoryTime { category, ms })
        .collect();
    summary.by_category.sort_by(|a, b| {
        b.ms.cmp(&a.ms)
            .then_with(|| a.category.label().cmp(b.category.label()))
    });
    summary.by_app = apps
        .into_iter()
        .map(|(app, ms)| AppTime { app, ms })
        .collect();
    summary
        .by_app
        .sort_by(|a, b| b.ms.cmp(&a.ms).then_with(|| a.app.cmp(&b.app)));
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::UnixMs;

    fn span(app: &str, category: Category, ms: u64) -> FocusSpan {
        FocusSpan {
            app: app.into(),
            category,
            title: String::new(),
            start: UnixMs(0),
            end: UnixMs(ms),
        }
    }

    #[test]
    fn totals_and_ordering() {
        let spans = vec![
            span("Chrome", Category::Media, 60_000),
            span("VS Code", Category::Work, 3 * 60_000),
            span("微信", Category::Comms, 30_000),
            span("Chrome", Category::Reading, 60_000),
        ];
        let s = summarize(&spans);
        assert_eq!(s.focused_ms, 5 * 60_000 + 30_000);
        assert_eq!(s.work_ms, 4 * 60_000 + 30_000);
        assert_eq!(s.spans, 4);
        assert_eq!(s.by_category[0].category, Category::Work);
        assert_eq!(s.by_app[0].app, "VS Code");
        // Chrome 两段合成一条。
        assert_eq!(s.by_app.iter().filter(|a| a.app == "Chrome").count(), 1);
        assert_eq!(s.by_app[1].ms, 2 * 60_000);
    }

    #[test]
    fn empty_summary() {
        let s = summarize(&[]);
        assert_eq!(s, Summary::default());
    }
}
