//! 运行时调试面板的快照组装、4Hz 推送与双向编辑/动作触发轮询。
//! 子模块导航：调试快照组装与地形摘要缓存 `snapshot`、CLI 快捷命令派发 `cli`。

mod cli;
mod snapshot;
pub(in crate::runtime) use snapshot::DebugTerrainCache;

use whisker_core::{
    event::Event,
    gaze::GazeMode,
    pomodoro::{PomodoroCommand, PomodoroPhase, PomodoroPreset, PomodoroStatus},
    time::MonoMs,
    world::DebugPatch,
};
use whisker_platform::debug::{DebugAction, DebugTrigger};

use super::{brain::Memory, *};

/// 调试面板内置日志缓冲上限（行）。
const DEBUG_LOG_CAP: usize = 120;

/// 格式化番茄钟实时状态摘要（空闲 / 专注 / 暂停 / 休息）。
pub(crate) fn format_pomodoro_summary(status: &PomodoroStatus) -> String {
    if status.phase == PomodoroPhase::Idle {
        return "空闲".to_string();
    }
    let label = if status.paused {
        "暂停"
    } else if status.phase == PomodoroPhase::Focus {
        "专注"
    } else {
        "休息"
    };
    format!(
        "{label} {}（第 {} 轮）",
        status.remaining_label, status.cycle
    )
}

/// 格式化长期记忆分级只读计数摘要（绝不输出任何记忆正文）。
pub(crate) fn format_memory_summary(notes: &[String]) -> String {
    let (mut core, mut routine, mut summary) = (0usize, 0usize, 0usize);
    let core_tier = Memory::tier_of("[核心] ");
    let summary_tier = Memory::tier_of("早期记忆摘要：");
    for note in notes {
        let tier = Memory::tier_of(note);
        if tier == core_tier {
            core += 1;
        } else if tier == summary_tier {
            summary += 1;
        } else {
            routine += 1;
        }
    }
    format!(
        "共 {} 条（核心 {core} / 普通 {routine} / 摘要 {summary}）",
        notes.len()
    )
}

impl App {
    /// 追加一条带本地时间戳 `[HH:MM:SS] [tag] msg` 的调试日志。
    pub(in crate::runtime) fn push_debug_log(&mut self, tag: &str, msg: &str) {
        let secs = self.local_now().0;
        let line = format!(
            "[{:02}:{:02}:{:02}] [{tag}] {msg}",
            secs / 3600,
            (secs / 60) % 60,
            secs % 60
        );
        if self.debug_log.len() >= DEBUG_LOG_CAP {
            self.debug_log.pop_front();
        }
        self.debug_log.push_back(line);
        self.debug_log_text = self.debug_log.make_contiguous().join("\r\n");
        self.debug_log_seq = self.debug_log_seq.saturating_add(1);
    }

    pub(in crate::runtime) fn set_debug_feedback_tagged(
        &mut self,
        tag: &str,
        text: impl Into<String>,
    ) {
        let text = text.into();
        self.push_debug_log(tag, &text);
        self.debug_feedback_seq = self.debug_feedback_seq.saturating_add(1);
        self.debug_feedback = Some((self.debug_feedback_seq, text));
    }

    pub(in crate::runtime) fn set_debug_feedback(&mut self, text: impl Into<String>) {
        self.set_debug_feedback_tagged("debug", text);
    }

    #[cfg(test)]
    pub(in crate::runtime) fn debug_cli_args_for_test(
        cmd: &whisker_platform::debug::DebugCliCommand,
        current_id: &str,
    ) -> Result<Vec<String>, String> {
        cli::build_cli_args(cmd, current_id)
    }

    #[cfg(test)]
    pub(in crate::runtime) fn dispatch_debug_cli_for_test<F>(
        &mut self,
        cmd: whisker_platform::debug::DebugCliCommand,
        runner: F,
    ) where
        F: FnOnce(Vec<String>, whisker_core::paths::AppDirs) -> Result<String, String>
            + Send
            + 'static,
    {
        cli::dispatch_with_runner(self, cmd, runner);
    }

    /// 轮询调试窗口回传的编辑、清除覆写、动作直触与持久化调试开关指令。
    pub(in crate::runtime) fn poll_debug_window(&mut self) -> io::Result<()> {
        let cli_updated = cli::drain_results(self);
        let actions = self.platform.drain_debug_actions();
        if actions.is_empty() {
            if cli_updated {
                self.maybe_update_debug_window(self.clock.mono(), true);
            }
            return Ok(());
        }
        let now = self.clock.mono();
        for action in actions {
            match action {
                DebugAction::Apply(edit) => {
                    let effects = self.world.apply_debug_patch(DebugPatch {
                        needs: edit.needs,
                        personality: edit.personality,
                        age_months: edit.age_months,
                        pos: edit.pos,
                        overrides: edit.overrides,
                    });
                    if !effects.is_empty() {
                        self.reset_fast_poll();
                        for effect in effects {
                            self.execute(effect)?;
                        }
                    }
                    self.set_debug_feedback("已应用调试修改（临时覆写仅内存生效）");
                }
                DebugAction::ClearOverrides => {
                    self.world.clear_debug_overrides();
                    self.set_debug_feedback("已清除所有临时覆写");
                }
                DebugAction::Trigger(trigger) => {
                    let msg = self.handle_debug_trigger(trigger, now)?;
                    self.logger.info("debug", &msg);
                    self.set_debug_feedback(msg);
                }
                DebugAction::SetWindowTerrain(on) => {
                    self.mutate_setting(|s| s.window_terrain = on);
                    let msg = if self.settings.window_terrain {
                        let _ = self.refresh_windows_for_menu(now);
                        "窗顶地形已开"
                    } else {
                        "窗顶地形已关（不再阻挡穿窗）"
                    };
                    self.logger.info("debug", msg);
                    self.set_debug_feedback(msg);
                }
                DebugAction::SetGazeAction(on) => {
                    let mode = if on {
                        GazeMode::Action
                    } else {
                        GazeMode::Cursor
                    };
                    self.mutate_setting(|s| s.gaze_mode = mode);
                    let msg = if on {
                        "眼神：配合动作（仅近距看鼠标）"
                    } else {
                        "眼神：跟随鼠标"
                    };
                    self.logger.info("debug", msg);
                    self.set_debug_feedback(msg);
                }
                DebugAction::ClearLog => {
                    self.debug_log.clear();
                    self.debug_log_text.clear();
                    self.debug_log_seq = self.debug_log_seq.saturating_add(1);
                    self.debug_feedback_seq = self.debug_feedback_seq.saturating_add(1);
                    self.debug_feedback = Some((self.debug_feedback_seq, "已清空调试日志".into()));
                }
                DebugAction::PomodoroStart25 => {
                    self.handle_debug_pomodoro(
                        PomodoroCommand::Start(PomodoroPreset::Classic.to_config()),
                        "番茄钟已开始（25/5）",
                    )?;
                }
                DebugAction::PomodoroTogglePause => {
                    let st = self.world.pomodoro_status(now);
                    if st.phase == PomodoroPhase::Idle {
                        self.set_debug_feedback("番茄钟未运行");
                    } else if st.paused {
                        self.handle_debug_pomodoro(PomodoroCommand::Resume, "番茄钟已继续")?;
                    } else {
                        self.handle_debug_pomodoro(PomodoroCommand::Pause, "番茄钟已暂停")?;
                    }
                }
                DebugAction::PomodoroSkip => {
                    self.handle_debug_pomodoro(PomodoroCommand::Skip, "番茄钟已跳过当前阶段")?;
                }
                DebugAction::PomodoroStop => {
                    self.handle_debug_pomodoro(PomodoroCommand::Stop, "番茄钟已停止")?;
                }
                DebugAction::RunCli(cmd) => {
                    cli::dispatch(self, cmd);
                }
            }
        }
        self.maybe_update_debug_window(now, true);
        Ok(())
    }

    fn handle_debug_pomodoro(&mut self, cmd: PomodoroCommand, feedback: &str) -> io::Result<()> {
        self.feed(vec![Event::Pomodoro(cmd)])?;
        self.logger.info("debug", feedback);
        self.set_debug_feedback(feedback);
        Ok(())
    }

    fn run_debug_effects(&mut self, effects: Vec<whisker_core::effect::Effect>) -> io::Result<()> {
        if !effects.is_empty() {
            self.reset_fast_poll();
            for effect in effects {
                self.execute(effect)?;
            }
        }
        Ok(())
    }

    fn handle_debug_trigger(&mut self, trigger: DebugTrigger, now: MonoMs) -> io::Result<String> {
        let unwrap_msg = |res: Result<String, String>| match res {
            Ok(m) | Err(m) => m,
        };
        let msg = match trigger {
            DebugTrigger::WalkLeft => unwrap_msg(self.trigger_walk(-1, now)),
            DebugTrigger::WalkRight => unwrap_msg(self.trigger_walk(1, now)),
            DebugTrigger::JumpUp => unwrap_msg(self.trigger_jump_direction(true, now)),
            DebugTrigger::JumpDown => unwrap_msg(self.trigger_jump_direction(false, now)),
            DebugTrigger::JumpHighest => unwrap_msg(self.trigger_jump_highest(now)),
            DebugTrigger::JumpFloor => unwrap_msg(self.trigger_jump_floor(now)),
            DebugTrigger::Peek => {
                let _ = self.refresh_windows_for_menu(now);
                match self.world.debug_trigger_behavior(Behavior::Peek, now) {
                    Ok(effects) => {
                        self.run_debug_effects(effects)?;
                        if self.world.behavior() == Behavior::Peek {
                            "已触发：探头".to_string()
                        } else {
                            "正在走向窗口边缘探头".to_string()
                        }
                    }
                    Err(err) => err.to_string(),
                }
            }
            DebugTrigger::ClearCooldowns => {
                self.world.clear_action_cooldowns();
                "已清空动作冷却与近期跳窗降权".to_string()
            }
            DebugTrigger::RefreshTerrain => {
                if self.windows_override.is_some() {
                    "注入窗口模式下不刷新真实窗口".to_string()
                } else if self.refresh_windows_for_menu(now) {
                    let count = self
                        .world
                        .terrain()
                        .platforms()
                        .iter()
                        .filter(|p| !p.id.is_work_floor())
                        .count();
                    format!("已刷新地形（{count} 个窗台）")
                } else {
                    "刷新地形失败，沿用上次快照（详见日志）".to_string()
                }
            }
            other => {
                let target = match other {
                    DebugTrigger::Groom => Behavior::Groom,
                    DebugTrigger::Yawn => Behavior::Yawn,
                    DebugTrigger::Stretch => Behavior::Stretch,
                    DebugTrigger::Type => Behavior::Type,
                    DebugTrigger::Knead => Behavior::Knead,
                    DebugTrigger::Pounce => Behavior::Pounce,
                    DebugTrigger::Watch => Behavior::Watch,
                    DebugTrigger::Sleep => Behavior::Sleep,
                    DebugTrigger::Idle => Behavior::Idle,
                    _ => unreachable!(),
                };
                match self.world.debug_trigger_behavior(target, now) {
                    Ok(effects) => {
                        self.run_debug_effects(effects)?;
                        format!("已触发：{}", target.label())
                    }
                    Err(err) => err.to_string(),
                }
            }
        };
        Ok(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whisker_core::pomodoro::Pomodoro;

    #[test]
    fn pomodoro_summary_formats_idle_focus_paused_and_break() {
        let mut p = Pomodoro::new();
        assert_eq!(format_pomodoro_summary(&p.status(MonoMs(0))), "空闲");
        p.start(PomodoroPreset::Classic, MonoMs(1_000));
        assert_eq!(
            format_pomodoro_summary(&p.status(MonoMs(49_000))),
            "专注 24:12（第 1 轮）"
        );
        assert!(p.pause(MonoMs(1_000 + 6 * 60_000 + 55_000)));
        assert_eq!(
            format_pomodoro_summary(&p.status(MonoMs(999_999))),
            "暂停 18:05（第 1 轮）"
        );
        assert!(p.resume(MonoMs(1_000_000)));
        p.skip(MonoMs(1_000_000));
        assert_eq!(
            format_pomodoro_summary(&p.status(MonoMs(1_010_000))),
            "休息 04:50（第 1 轮）"
        );
    }

    #[test]
    fn memory_summary_counts_tiers_without_leaking_note_text() {
        let notes = vec![
            "[核心] 叫我阿星".to_string(),
            "喜欢喝乌龙茶".to_string(),
            "今天下午写代码".to_string(),
            "刚去倒了杯水".to_string(),
            "早期记忆摘要：昨天去了公园".to_string(),
        ];
        let summary = format_memory_summary(&notes);
        assert_eq!(summary, "共 5 条（核心 2 / 普通 2 / 摘要 1）");
        for secret in ["阿星", "乌龙茶", "写代码", "倒了杯水", "公园"] {
            assert!(!summary.contains(secret), "摘要不得泄露原文：{summary}");
        }
    }
}
