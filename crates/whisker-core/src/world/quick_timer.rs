//! 「快捷小闹钟 / 喝水歇眼」纯内核极简倒计时状态机（ID-65）：支持 1..=180 分钟快捷定时、文案裁剪与默认兜底、到期温和提醒及 5 类静默门控。

use crate::affect::AffectChannel;

use super::*;

/// 快捷倒计时最小分钟数。
pub const QUICK_TIMER_MIN_MINUTES: u16 = 1;
/// 快捷倒计时最大分钟数。
pub const QUICK_TIMER_MAX_MINUTES: u16 = 180;
/// 快捷倒计时提醒文案最大字符数。
pub const QUICK_TIMER_MAX_LABEL_CHARS: usize = 32;
/// 空文案时使用的默认提醒文案。
pub const QUICK_TIMER_DEFAULT_LABEL: &str = "喝口水歇歇眼~";
/// 到期温和提醒气泡默认展示时长（毫秒）。
const QUICK_TIMER_SPEAK_MS: u64 = 6_000;

/// 供控制面与测试读取的只读快捷倒计时状态快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickTimerStatus {
    pub active: bool,
    pub remaining_ms: u64,
    pub total_ms: u64,
    pub label: String,
    pub completed_count: u32,
}

/// `World` 内部持有的快捷倒计时状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone, Default)]
pub(super) struct QuickTimerState {
    active: bool,
    started_at: MonoMs,
    total_ms: u64,
    label: String,
    completed_count: u32,
}

impl QuickTimerState {
    pub(super) fn new() -> Self {
        Self::default()
    }

    fn sanitize_label(raw: &str) -> String {
        let cleaned: String = raw
            .trim()
            .chars()
            .filter(|ch| !ch.is_control())
            .take(QUICK_TIMER_MAX_LABEL_CHARS)
            .collect();
        if cleaned.is_empty() {
            QUICK_TIMER_DEFAULT_LABEL.to_string()
        } else {
            cleaned
        }
    }

    fn status(&self, now: MonoMs) -> QuickTimerStatus {
        if !self.active {
            return QuickTimerStatus {
                active: false,
                remaining_ms: 0,
                total_ms: 0,
                label: String::new(),
                completed_count: self.completed_count,
            };
        }
        let elapsed = now.0.saturating_sub(self.started_at.0);
        QuickTimerStatus {
            active: true,
            remaining_ms: self.total_ms.saturating_sub(elapsed),
            total_ms: self.total_ms,
            label: self.label.clone(),
            completed_count: self.completed_count,
        }
    }
}

impl World {
    /// 导出只读快捷倒计时状态快照。
    pub fn quick_timer_status(&self, now: MonoMs) -> QuickTimerStatus {
        self.quick_timer.status(now)
    }

    /// 快捷倒计时到期是否命中 5 类静默门控（全屏、密码框、免打扰、开箱、离场及捂眼）。
    fn quick_timer_silent(&self) -> bool {
        self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.do_not_disturb
            || self.onboard.is_some()
            || self.depart.is_some()
    }

    /// 处理 `Event::StartQuickTimer`：钳位分钟数与裁剪文案，开启单次快捷倒计时。
    pub(super) fn handle_start_quick_timer(&mut self, minutes: u16, label: String) -> Vec<Effect> {
        let now = self.last_mono.unwrap_or(self.last_tick);
        let clamped_mins = minutes.clamp(QUICK_TIMER_MIN_MINUTES, QUICK_TIMER_MAX_MINUTES);
        self.quick_timer.active = true;
        self.quick_timer.started_at = now;
        self.quick_timer.total_ms = u64::from(clamped_mins).saturating_mul(60_000);
        self.quick_timer.label = QuickTimerState::sanitize_label(&label);
        vec![Effect::Present]
    }

    /// 处理 `Event::CancelQuickTimer`：立即取消当前快捷倒计时。
    pub(super) fn handle_cancel_quick_timer(&mut self) -> Vec<Effect> {
        self.quick_timer.active = false;
        self.quick_timer.total_ms = 0;
        self.quick_timer.label.clear();
        vec![Effect::Present]
    }

    /// 每拍检查快捷倒计时是否到期；静默态到期仅安静收尾，不弹气泡不发声。
    pub(super) fn tick_quick_timer(&mut self, now: MonoMs) -> Vec<Effect> {
        if !self.quick_timer.active {
            return Vec::new();
        }
        let elapsed = now.0.saturating_sub(self.quick_timer.started_at.0);
        if elapsed < self.quick_timer.total_ms {
            return Vec::new();
        }
        let label = std::mem::take(&mut self.quick_timer.label);
        self.quick_timer.active = false;
        self.quick_timer.total_ms = 0;
        self.quick_timer.completed_count = self.quick_timer.completed_count.saturating_add(1);

        if self.quick_timer_silent() {
            return vec![Effect::Present];
        }

        self.affect.apply_impulse(AffectChannel::Joy, 0.15);
        self.say_with_kind(
            label.clone(),
            crate::behavior::SpeechKind::Passive,
            now,
            QUICK_TIMER_SPEAK_MS,
        );
        let mut effects = Vec::with_capacity(3);
        if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.72, now) {
            effects.push(snd);
        }
        effects.push(Effect::Speak {
            text: label,
            ms: QUICK_TIMER_SPEAK_MS,
            reason: Reason::Water,
        });
        effects.push(Effect::Present);
        effects
    }
}
