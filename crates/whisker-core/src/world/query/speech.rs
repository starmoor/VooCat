//! `World` 的气泡发言、提醒确认/延后同步与活跃气泡只读查询接口。

use super::*;
use crate::time::LocalDay;

impl World {
    /// 让猫说一句话，`ms` 毫秒后收起。睡着时先坐起来：闭着眼说话不像话。
    pub fn say(&mut self, text: impl Into<String>, now: MonoMs, ms: u64) {
        self.say_with_kind(text, crate::behavior::SpeechKind::Passive, now, ms);
    }

    /// 按指定交互档位让猫说一句话；`AckRequired` 常驻不自动收起，需点击确认或显式关闭。
    pub fn say_with_kind(
        &mut self,
        text: impl Into<String>,
        kind: crate::behavior::SpeechKind,
        now: MonoMs,
        ms: u64,
    ) {
        let text: String = text.into();
        let cut = fit_speech(&text);
        self.wake_behavior(now);
        self.behavior.say_with_kind(cut, kind, now, ms);
    }

    /// 说一条绑定提醒 ID 的常驻确认气泡。
    pub fn say_reminder(&mut self, id: impl Into<String>, text: impl Into<String>, now: MonoMs) {
        let text: String = text.into();
        let cut = fit_speech(&text);
        self.wake_behavior(now);
        self.behavior.say_reminder(id, cut, now);
    }

    /// 立即收起当前发言气泡。
    pub fn dismiss_bubble(&mut self) {
        self.behavior.dismiss_bubble();
    }

    /// 设置本实例是否触发手动定时提醒（多实例运行时仅中枢为 `true`）。
    pub fn set_reminders_enabled(&mut self, enabled: bool) {
        self.mind.set_reminders_enabled(enabled);
    }

    /// 标记指定提醒已被用户确认完成；单次提醒仅在此刻才标为 `done`。
    pub fn ack_reminder(&mut self, id: &str, now: UnixMs, day: LocalDay) {
        self.mind.ack_reminder(id, now, day);
    }

    /// 同步指定提醒的触发基线。
    pub fn mark_reminder_fired(&mut self, id: &str, now: UnixMs, day: LocalDay) {
        self.mind.mark_reminder_fired(id, now, day);
    }

    /// 同步指定提醒的稍后提醒截止时刻与待确认状态。
    pub fn snooze_reminder(&mut self, id: &str, snooze_until_ms: u64) {
        self.mind.snooze_reminder(id, snooze_until_ms);
    }

    /// 当前活跃气泡绑定的提醒 ID（非提醒气泡返回 `None`）。
    pub fn bubble_reminder_id(&self, now: MonoMs) -> Option<&str> {
        if self.depart.is_some() || self.onboard.is_some() {
            return None;
        }
        self.behavior
            .bubble
            .as_ref()
            .filter(|b| b.is_active(now))
            .and_then(|b| b.reminder_id.as_deref())
    }

    /// 此刻该显示的话及交互档位。
    pub fn speech_bubble(&self, now: MonoMs) -> Option<(&str, crate::behavior::SpeechKind)> {
        if self.depart.is_some() {
            return None;
        }
        if let Some(ob) = &self.onboard {
            return ob
                .speech()
                .map(|text| (text, crate::behavior::SpeechKind::Passive));
        }
        self.behavior
            .bubble
            .as_ref()
            .filter(|b| b.is_active(now))
            .map(|b| (b.text.as_str(), b.kind))
    }

    /// 此刻该显示的话。
    pub fn speech(&self, now: MonoMs) -> Option<&str> {
        self.speech_bubble(now).map(|(text, _)| text)
    }
}
