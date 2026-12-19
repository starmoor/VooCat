//! 大模型定时提醒工具的查询与取消分支（list_reminders / cancel_reminder）。

use super::super::super::*;

impl App {
    pub(in super::super) fn tool_list_reminders_outcome(
        &self,
        args: &serde_json::Value,
    ) -> (bool, String) {
        const LIST_TOOL_CAP: usize = 30;
        let include_done = args
            .get("include_done")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let entries = match crate::reminders::load(&self.reminders_path) {
            Ok(entries) => entries,
            Err(e) => return (false, format!("读提醒表失败：{e}")),
        };
        let is_done = |e: &crate::reminders::ReminderEntry| {
            matches!(
                e.schedule(),
                whisker_core::mind::ReminderSchedule::Once { done: true, .. }
            )
        };
        let filtered: Vec<_> = entries
            .iter()
            .filter(|e| include_done || !is_done(e))
            .collect();
        if filtered.is_empty() {
            return if !entries.is_empty() && !include_done {
                (
                    true,
                    format!("当前没有待触发提醒（另有 {} 条已完成）", entries.len()),
                )
            } else {
                (true, "当前没有任何提醒".into())
            };
        }
        let now_ms = self.clock.unix().0;
        let offset_secs = self.local_offset(self.clock.mono());
        let total = filtered.len();
        let items: Vec<String> = filtered
            .into_iter()
            .take(LIST_TOOL_CAP)
            .map(|e| {
                let mut line =
                    crate::runtime::context::format_reminder_line(e, now_ms, offset_secs);
                if is_done(e) {
                    line.push_str("（已完成）");
                }
                if !e.enabled {
                    line.push_str("（已停用）");
                }
                line
            })
            .collect();
        let header = if total > LIST_TOOL_CAP {
            format!("共 {total} 条（仅显示前 {LIST_TOOL_CAP} 条）")
        } else {
            format!("共 {total} 条")
        };
        (true, format!("{header}：{}", items.join("；")))
    }

    pub(in super::super) fn tool_cancel_reminder_outcome(
        &mut self,
        args: &serde_json::Value,
    ) -> (bool, String) {
        let Some(id) = args
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return (false, "没给提醒编号 id".into());
        };
        if !id.starts_with('r') || id.len() < 2 || id.chars().any(char::is_whitespace) {
            return (false, format!("提醒编号 id 格式不对：{id}，应形如 r1"));
        }
        match self.worker.as_ref() {
            Some(worker) if worker.remove_reminder(self.reminders_path.clone(), id.to_string()) => {
                (true, format!("正在后台取消提醒 {id}，删好了会重读提醒表"))
            }
            _ => (false, "后台线程不在，提醒没取消".into()),
        }
    }
}
