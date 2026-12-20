//! 调试面板的动作直触、番茄钟命令转发与地形刷新执行辅助方法。

use std::io;

use whisker_core::{
    behavior::Behavior, event::Event, pomodoro::PomodoroCommand, time::MonoMs,
    world::MENU_REPLAY_ONBOARD,
};
use whisker_platform::debug::DebugTrigger;

use super::App;
use crate::runtime::menu::ContextAction;

impl App {
    pub(super) fn handle_debug_pomodoro(
        &mut self,
        cmd: PomodoroCommand,
        feedback: &str,
    ) -> io::Result<()> {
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

    pub(in crate::runtime) fn handle_debug_trigger(
        &mut self,
        trigger: DebugTrigger,
        now: MonoMs,
    ) -> io::Result<String> {
        let unwrap_msg = |res: Result<String, String>| match res {
            Ok(m) | Err(m) => m,
        };
        let msg = match trigger {
            DebugTrigger::WalkLeft => unwrap_msg(self.trigger_walk(-1, now)),
            DebugTrigger::WalkRight => unwrap_msg(self.trigger_walk(1, now)),
            DebugTrigger::JumpWindow => unwrap_msg(self.trigger_jump_window(now)),
            DebugTrigger::JumpUp => unwrap_msg(self.trigger_jump_direction(true, now)),
            DebugTrigger::JumpDown => unwrap_msg(self.trigger_jump_direction(false, now)),
            DebugTrigger::JumpHighest => unwrap_msg(self.trigger_jump_highest(now)),
            DebugTrigger::JumpFloor => unwrap_msg(self.trigger_jump_floor(now)),
            DebugTrigger::ShowStatus => {
                let note = self.format_runtime_status_note(now);
                self.say_menu_note(note.clone(), now, 4500);
                note
            }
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
            DebugTrigger::ReplayOnboard => {
                self.feed(vec![Event::Menu {
                    item: MENU_REPLAY_ONBOARD,
                    now,
                }])?;
                "已触发：重看开箱".to_string()
            }
            DebugTrigger::TogglePeekBox
            | DebugTrigger::ToggleYarnBall
            | DebugTrigger::ToggleSunbath
            | DebugTrigger::ToggleScratch
            | DebugTrigger::TriggerPawprints
            | DebugTrigger::ToggleNest
            | DebugTrigger::ToggleDeskPlant
            | DebugTrigger::WaterDeskPlant
            | DebugTrigger::ResetProps
            | DebugTrigger::DrinkTogether
            | DebugTrigger::CycleDailyMood
            | DebugTrigger::ToggleBreathingGuide
            | DebugTrigger::ExportSticker
            | DebugTrigger::ToggleLaser
            | DebugTrigger::DailyReview
            | DebugTrigger::WeeklyRecap => {
                let (action, label) = match trigger {
                    DebugTrigger::TogglePeekBox => (ContextAction::TogglePeekBox, "钻纸箱"),
                    DebugTrigger::ToggleYarnBall => (ContextAction::ToggleYarnBall, "毛线球"),
                    DebugTrigger::ToggleSunbath => (ContextAction::ToggleSunbath, "晒太阳"),
                    DebugTrigger::ToggleScratch => (ContextAction::ToggleScratch, "猫抓板"),
                    DebugTrigger::TriggerPawprints => (ContextAction::TriggerPawprints, "踩屏幕"),
                    DebugTrigger::ToggleNest => (ContextAction::ToggleNest, "小猫窝"),
                    DebugTrigger::ToggleDeskPlant => (ContextAction::ToggleDeskPlant, "小花盆"),
                    DebugTrigger::WaterDeskPlant => (ContextAction::WaterDeskPlant, "给花盆浇水"),
                    DebugTrigger::ResetProps => (ContextAction::ResetProps, "道具复位"),
                    DebugTrigger::DrinkTogether => (ContextAction::DrinkTogether, "一起喝水打卡"),
                    DebugTrigger::CycleDailyMood => (ContextAction::CycleDailyMood, "今日心情打卡"),
                    DebugTrigger::ToggleBreathingGuide => {
                        (ContextAction::ToggleBreathingGuide, "呼吸放松")
                    }
                    DebugTrigger::ExportSticker => (ContextAction::ExportSticker, "拍贴纸"),
                    DebugTrigger::ToggleLaser => (ContextAction::ToggleLaser, "追逐游戏"),
                    DebugTrigger::DailyReview => (ContextAction::DailyReview, "今日回顾"),
                    DebugTrigger::WeeklyRecap => (ContextAction::WeeklyRecap, "本周周报"),
                    _ => unreachable!(),
                };
                self.handle_companion_action(action, now)?;
                format!("已触发：{label}")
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
