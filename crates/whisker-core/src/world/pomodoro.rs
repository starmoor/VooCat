//! 番茄钟陪伴模式在 `World` 中的接入：状态查询、命令分发、阶段切换反馈与休息伸懒腰气泡。

use crate::pomodoro::{PomodoroCommand, PomodoroEvent, PomodoroStatus};

use super::*;

const BREAK_REMINDER_TEXT: &str = "专注完成，起来伸个懒腰吧";
const FOCUS_RESUMED_TEXT: &str = "休息结束，继续一起专注吧";
const FOCUS_RESUMED_MS: u64 = 4_000;

impl World {
    /// 获取当前番茄钟只读状态快照。
    pub fn pomodoro_status(&self, now: MonoMs) -> PomodoroStatus {
        self.pomodoro.status(now)
    }

    /// 是否处于番茄钟专注低打扰静默态（专注中且未暂停）。
    pub fn is_pomodoro_quiet_focus(&self) -> bool {
        self.pomodoro.is_quiet_focus()
    }

    pub(super) fn handle_pomodoro_command(&mut self, cmd: PomodoroCommand) -> Vec<Effect> {
        let now = self.last_mono.unwrap_or(self.last_tick);
        let event = match cmd {
            PomodoroCommand::Start(config) => Some(self.pomodoro.start(config, now)),
            PomodoroCommand::Pause => {
                self.pomodoro.pause(now);
                None
            }
            PomodoroCommand::Resume => {
                self.pomodoro.resume(now);
                None
            }
            PomodoroCommand::Skip => self.pomodoro.skip(now),
            PomodoroCommand::Stop => self.pomodoro.stop(),
        };
        let Some(ev) = event else {
            return Vec::new();
        };
        let mut effects = self.apply_pomodoro_event(ev, now);
        if matches!(
            ev,
            PomodoroEvent::BreakStarted { .. } | PomodoroEvent::FocusStarted { cycle: 2.. }
        ) {
            effects.push(Effect::Present);
        }
        effects
    }

    pub(super) fn tick_pomodoro(&mut self, now: MonoMs) -> Vec<Effect> {
        let before = self.pomodoro.completed_cycles();
        let Some(ev) = self.pomodoro.tick(now) else {
            return Vec::new();
        };
        if self.pomodoro.completed_cycles() > before {
            self.milestones.note_pomodoro_completed();
        }
        self.apply_pomodoro_event(ev, now)
    }

    fn apply_pomodoro_event(&mut self, event: PomodoroEvent, now: MonoMs) -> Vec<Effect> {
        match event {
            PomodoroEvent::BreakStarted { .. } => {
                if self.onboard.is_some()
                    || self.depart.is_some()
                    || self.behavior.is_held()
                    || self.cover.is_active()
                    || self.perception.password_focus
                    || self.behavior.current == Behavior::Sleep
                {
                    return Vec::new();
                }
                self.say_with_kind(
                    BREAK_REMINDER_TEXT,
                    crate::behavior::SpeechKind::AckRequired,
                    now,
                    0,
                );
                self.stats.apply(Action::Stretch);
                self.behavior.note_action(Action::Stretch, now);
                self.apply_care_reaction(Action::Stretch, now);
                let mut effects = Vec::new();
                if let Some(snd) = self.try_emit_sound(SoundCue::Chime, 0.70, now) {
                    effects.push(snd);
                }
                effects
            }
            PomodoroEvent::FocusStarted { cycle } => {
                if cycle <= 1
                    || self.onboard.is_some()
                    || self.depart.is_some()
                    || self.cover.is_active()
                    || self.perception.password_focus
                {
                    return Vec::new();
                }
                self.say_with_kind(
                    FOCUS_RESUMED_TEXT,
                    crate::behavior::SpeechKind::Passive,
                    now,
                    FOCUS_RESUMED_MS,
                );
                Vec::new()
            }
            PomodoroEvent::Stopped => Vec::new(),
        }
    }
}
