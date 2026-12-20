//! 右键陪伴与调试触发中的呼吸引导、桌面道具、布局复位与伴随白噪音运行期同步。

use std::io;

use whisker_core::{
    event::Event, gaze::CoverPhase, pomodoro::PomodoroPhase, time::MonoMs, world::PlantStage,
};

use super::super::{App, ContextAction};

/// 将桌面小花盆成长阶段映射为中文标签。
pub(in crate::runtime) const fn plant_stage_label(stage: PlantStage) -> &'static str {
    match stage {
        PlantStage::Seedling => "小幼苗",
        PlantStage::Sprout => "嫩绿小芽",
        PlantStage::Leafy => "葱郁猫草",
        PlantStage::Budding => "含苞花蕾",
        PlantStage::Blooming => "绽放小花",
    }
}

impl App {
    /// 执行呼吸引导、桌面道具与布局复位动作；未命中则返回 `Ok(false)`。
    pub(super) fn handle_appearance_or_prop_action(
        &mut self,
        action: ContextAction,
        now: MonoMs,
    ) -> io::Result<bool> {
        match action {
            ContextAction::ToggleBreathingGuide => {
                let was_active = self.world.breathing_active();
                self.world.note_mono(now);
                self.feed(vec![Event::ToggleBreathingGuide { enable: None }])?;
                let now_active = self.world.breathing_active();
                if !self.world.perception().has_fullscreen()
                    && !self.world.is_onboarding()
                    && !self.world.is_departing()
                    && !self.world.perception().password_focus
                    && self.world.cover_phase() == CoverPhase::Off
                {
                    let msg = if now_active {
                        "跟着一起吸气、停住、慢慢呼气～"
                    } else if was_active {
                        "呼吸引导已停止，放松一下吧"
                    } else {
                        "当前状态暂时不能开始呼吸引导"
                    };
                    self.say_menu_note(msg.to_string(), now, 3200);
                }
            }
            ContextAction::ToggleDeskPlant => {
                let was_active = self.world.plant_active();
                self.world.note_mono(now);
                self.feed(vec![Event::TogglePlant { enable: None }])?;
                let now_active = self.world.plant_active();
                if !self.world.perception().has_fullscreen()
                    && !self.world.is_onboarding()
                    && !self.world.is_departing()
                    && !self.world.perception().password_focus
                    && self.world.cover_phase() == CoverPhase::Off
                {
                    let msg = if now_active {
                        let stage = plant_stage_label(self.world.plant_snapshot().stage);
                        format!("小花盆摆好啦（{stage}）")
                    } else if was_active {
                        "先把小花盆收起来啦".to_string()
                    } else {
                        "当前状态暂时不能摆出小花盆".to_string()
                    };
                    self.say_menu_note(msg, now, 2800);
                }
            }
            ContextAction::WaterDeskPlant => {
                self.world.note_mono(now);
                self.feed(vec![Event::WaterPlant])?;
            }
            ContextAction::ToggleNest => {
                let placed = self.world.nest_status().placed;
                self.world.note_mono(now);
                if placed {
                    self.feed(vec![Event::RemoveNest])?;
                    self.say_menu_note("把小猫窝先收起来啦".to_string(), now, 2600);
                } else {
                    self.feed(vec![Event::PlaceNest(None)])?;
                    let msg = if self.world.nest_status().placed {
                        "小猫窝摆好啦，累了就进去蜷一会儿"
                    } else {
                        "当前处于专注或静默门控，暂时不能放小猫窝"
                    };
                    self.say_menu_note(msg.to_string(), now, 2800);
                }
            }
            ContextAction::ResetProps => {
                let _ = self.world.reset_prop_anchors();
                if !self.world.perception().has_fullscreen()
                    && !self.world.is_onboarding()
                    && !self.world.is_departing()
                    && !self.world.perception().password_focus
                    && self.world.cover_phase() == CoverPhase::Off
                {
                    self.say_menu_note("已将猫窝与小水碗放回桌面舒适角落".to_string(), now, 2800);
                }
            }
            ContextAction::TriggerPawprints => {
                let before = self.world.pawprints_trigger_count();
                self.world.note_mono(now);
                self.feed(vec![Event::Pawprints])?;
                let msg = if self.world.pawprints_trigger_count() > before {
                    "啪嗒啪嗒，在屏幕上踩几串小肉垫梅花印"
                } else {
                    "当前处于免打扰或专注门控，暂时不踩屏幕啦"
                };
                self.say_menu_note(msg.to_string(), now, 2600);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 计算当前实际可发声的伴随环境音类型：静音、免打扰、开箱、退场、全屏、密码框与隐私捂眼下严格返回 `Off`；
    /// 开启「专注自动伴随音」时，仅番茄钟专注期发声（若原设为 `Off` 则默认使用 `Purr`），休息/暂停/未开启番茄钟时自动停播。
    pub(in crate::runtime) fn active_ambient_sound(
        &self,
    ) -> whisker_platform::sound::AmbientSoundKind {
        use whisker_platform::sound::AmbientSoundKind;
        let perc = self.world.perception();
        if self.settings.effective_volume() == 0
            || self.settings.do_not_disturb
            || self.world.is_onboarding()
            || self.world.is_departing()
            || perc.password_focus
            || perc.has_fullscreen()
            || self.world.cover_phase() != CoverPhase::Off
        {
            return AmbientSoundKind::Off;
        }
        let configured = self
            .settings
            .ambient_sound
            .resolve_kind(self.world.weather_kind());
        if self.settings.ambient_follow_pomodoro {
            let pomo = self.world.pomodoro_status(self.clock.mono());
            if pomo.phase == PomodoroPhase::Focus && !pomo.paused {
                if configured == AmbientSoundKind::Off {
                    AmbientSoundKind::Purr
                } else {
                    configured
                }
            } else {
                AmbientSoundKind::Off
            }
        } else {
            configured
        }
    }
}
