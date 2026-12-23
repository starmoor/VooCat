//! 设置面板第 6 页「专注与提醒」的 Win32 布局规格与卡片转换（纯逻辑已下沉至 `whisker_platform::settings::reminders`）。

use whisker_render::ui::UiRect;

use crate::ui::{card_list::CardItem, card_list::CardListSpec, pill_group::PillGroupSpec};

pub(super) use whisker_platform::settings::reminders::{
    ReminderSlot, extract_slot_editor, flags_to_days_expr, match_pomo_preset, preset_minutes,
    reminder_rule_summary,
};

/// 番茄钟预设胶囊标签（末项固定为「自定义」）。
pub(super) const POMO_PRESET_LABELS: [&str; 4] = ["25/5", "50/10", "15/3", "自定义"];
/// 星期多选胶囊标签（ISO 1..=7 对应索引 0..=6）。
pub(super) const WEEKDAY_LABELS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

/// 番茄钟预设胶囊组逻辑矩形（Page 5 Card 0）。
pub(super) const POMO_PILL_SPEC: PillGroupSpec = PillGroupSpec {
    rect: UiRect::new(212.0, 76.0, 320.0, 26.0),
    gap: 8.0,
    radius: 13.0,
};

/// 星期多选胶囊组逻辑矩形（Page 5 Card 1 每天模式）。
pub(super) const WEEKDAY_PILL_SPEC: PillGroupSpec = PillGroupSpec {
    rect: UiRect::new(298.0, 504.0, 342.0, 26.0),
    gap: 5.0,
    radius: 13.0,
};

/// 自绘提醒卡片列表逻辑矩形（Page 5 Card 1）。
pub(super) const REM_CARD_LIST_SPEC: CardListSpec = CardListSpec {
    rect: UiRect::new(212.0, 250.0, 532.0, 166.0),
    row_h: 50.0,
    gap: 6.0,
    radius: 10.0,
};

/// 将提醒槽位转换为 `ui::card_list` 渲染条目。
pub(super) fn reminder_slot_to_card(slot: &ReminderSlot) -> CardItem {
    let (title, toggle_on) = match slot {
        ReminderSlot::Existing(view) => (view.text.clone(), (!view.done).then_some(view.enabled)),
        ReminderSlot::Added(rem) => (rem.text.clone(), Some(true)),
    };
    CardItem {
        title,
        subtitle: reminder_rule_summary(slot),
        toggle_on,
        action_label: Some("删".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whisker_platform::settings::ReminderView;

    #[test]
    fn reminder_slot_to_card_maps_title_toggle_and_delete_action() {
        let daily_view = ReminderView {
            id: "r1".to_string(),
            text: "站起来活动".to_string(),
            every_minutes: 1440,
            window: Some("daily:10:30".to_string()),
            enabled: true,
            weekdays: Some(vec![1, 3, 5]),
            done: false,
        };
        let slot = ReminderSlot::Existing(daily_view);
        let card = reminder_slot_to_card(&slot);
        assert_eq!(card.title, "站起来活动");
        assert_eq!(card.subtitle, "周一、三、五 10:30");
        assert_eq!(card.toggle_on, Some(true));
        assert_eq!(card.action_label.as_deref(), Some("删"));
    }
}
