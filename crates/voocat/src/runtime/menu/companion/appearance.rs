//! 右键陪伴菜单中的呼吸引导、桌面道具、外观皮肤、微天气、伴随白噪音与布局复位交互。

use std::io;

use whisker_core::{
    event::{Event, WeatherKind},
    gaze::CoverPhase,
    pomodoro::PomodoroPhase,
    time::MonoMs,
    world::PlantStage,
};

use crate::settings::AppSettings;

use super::super::{App, CompanionMenuState, ContextAction, check_label};

/// 将微天气枚举映射为右键菜单展示标签。
pub(in crate::runtime) const fn weather_label(kind: WeatherKind) -> &'static str {
    match kind {
        WeatherKind::Clear => "晴",
        WeatherKind::Sunbeam => "晴光",
        WeatherKind::Rain => "细雨",
        WeatherKind::Snow => "飘雪",
        WeatherKind::Leaves => "落叶",
    }
}

/// 按 `Clear → Sunbeam → Rain → Snow → Leaves → Clear` 顺序循环切换微天气。
pub(in crate::runtime) const fn next_weather(cur: WeatherKind) -> WeatherKind {
    match cur {
        WeatherKind::Clear => WeatherKind::Sunbeam,
        WeatherKind::Sunbeam => WeatherKind::Rain,
        WeatherKind::Rain => WeatherKind::Snow,
        WeatherKind::Snow => WeatherKind::Leaves,
        WeatherKind::Leaves => WeatherKind::Clear,
    }
}

/// 将桌面小花盆成长阶段映射为右键菜单中文标签。
pub(in crate::runtime) const fn plant_stage_label(stage: PlantStage) -> &'static str {
    match stage {
        PlantStage::Seedling => "小幼苗",
        PlantStage::Sprout => "嫩绿小芽",
        PlantStage::Leafy => "葱郁猫草",
        PlantStage::Budding => "含苞花蕾",
        PlantStage::Blooming => "绽放小花",
    }
}

/// 追加呼吸引导、桌面道具（小猫窝、小花盆、布局复位、踩踩屏幕）、微天气、小配饰、气泡皮肤、月光柔化与伴随白噪音菜单项。
pub(super) fn append_appearance_and_prop_items(
    items: &mut Vec<(String, Option<ContextAction>)>,
    settings: &AppSettings,
    state: CompanionMenuState,
) {
    let breathing_label = if state.breathing_active {
        "停止呼吸引导"
    } else {
        "专注呼吸放松"
    };
    items.push((
        breathing_label.to_string(),
        Some(ContextAction::ToggleBreathingGuide),
    ));
    let nest_label = if state.nest_placed {
        "收回小猫窝"
    } else {
        "放置小猫窝"
    };
    items.push((nest_label.to_string(), Some(ContextAction::ToggleNest)));
    let plant_label = if state.plant_active {
        format!("收起小花盆（{}）", plant_stage_label(state.plant_stage))
    } else {
        "摆出小花盆".to_string()
    };
    items.push((plant_label, Some(ContextAction::ToggleDeskPlant)));
    let water_label = if state.plant_waterings > 0 {
        format!("给小花盆浇水（{}次）", state.plant_waterings)
    } else {
        "给小花盆浇水".to_string()
    };
    items.push((water_label, Some(ContextAction::WaterDeskPlant)));
    items.push((
        "复位猫窝/水碗位置".to_string(),
        Some(ContextAction::ResetProps),
    ));
    items.push((
        "踩踩屏幕".to_string(),
        Some(ContextAction::TriggerPawprints),
    ));
    items.push((
        format!("桌面微天气：{}", weather_label(state.weather)),
        Some(ContextAction::CycleWeather),
    ));
    items.push((
        format!(
            "小配饰：{}",
            crate::settings::accessory_menu_label(settings.accessory_kind())
        ),
        Some(ContextAction::CycleAccessory),
    ));
    items.push((
        format!(
            "气泡皮肤：{}",
            crate::settings::bubble_skin_menu_label(settings.bubble_skin_kind())
        ),
        Some(ContextAction::CycleBubbleSkin),
    ));
    items.push((
        check_label(settings.moonlight_tint, "深夜月光柔化"),
        Some(ContextAction::ToggleMoonlightTint),
    ));
    items.push((
        format!("伴随白噪音：{}", settings.ambient_sound.label()),
        Some(ContextAction::CycleAmbientSound),
    ));
    items.push((
        format!(
            "白噪音音量：{}",
            crate::settings::ambient_volume_preset_label(settings.ambient_volume)
        ),
        Some(ContextAction::CycleAmbientVolume),
    ));
    items.push((
        check_label(settings.ambient_follow_pomodoro, "专注自动伴随音"),
        Some(ContextAction::ToggleAmbientFollowPomodoro),
    ));
}

impl App {
    /// 执行呼吸引导、桌面道具、布局复位、微天气、配饰、气泡皮肤、月光柔化与伴随白噪音动作；未命中则返回 `Ok(false)`。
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
            ContextAction::CycleWeather => {
                let next = next_weather(self.world.weather_kind());
                self.world.note_mono(now);
                self.feed(vec![Event::Weather(next)])?;
                self.sync_ambient_audio();
                let msg = match next {
                    WeatherKind::Clear => "窗外放晴啦，收起桌面微天气",
                    WeatherKind::Sunbeam => "窗边洒下一束暖阳晴光",
                    WeatherKind::Rain => "窗外下起一阵安静的小细雨",
                    WeatherKind::Snow => "桌面飘起轻柔的小雪花",
                    WeatherKind::Leaves => "窗外飘过几片暖色落叶",
                };
                self.say_menu_note(msg.to_string(), now, 2800);
            }
            ContextAction::CycleAccessory => {
                let next = crate::settings::next_accessory(self.settings.accessory_kind());
                self.mutate_setting(|s| s.accessory = next.as_str().to_string());
                self.look.accessory = next;
                let msg = if next == whisker_render::AccessoryKind::None {
                    "摘下小配饰啦，恢复清爽小猫".to_string()
                } else {
                    format!("戴上「{}」啦，好看吗喵", next.label_zh())
                };
                self.say_menu_note(msg, now, 2800);
            }
            ContextAction::CycleBubbleSkin => {
                let next = crate::settings::next_bubble_skin(self.settings.bubble_skin_kind());
                self.mutate_setting(|s| s.bubble_skin = next.as_str().to_string());
                let msg = format!(
                    "气泡皮肤切到「{}」啦",
                    crate::settings::bubble_skin_menu_label(next)
                );
                self.say_menu_note(msg, now, 2600);
            }
            ContextAction::ToggleMoonlightTint => {
                self.mutate_setting(|s| s.moonlight_tint = !s.moonlight_tint);
                let msg = if self.settings.moonlight_tint {
                    "深夜月光柔化已开启，夜里更柔和"
                } else {
                    "深夜月光柔化已关闭"
                };
                self.say_menu_note(msg.to_string(), now, 2600);
            }
            ContextAction::CycleAmbientSound => {
                self.mutate_setting(|s| s.ambient_sound = s.ambient_sound.next());
                self.sync_ambient_audio();
                let setting = self.settings.ambient_sound;
                let effective = self.active_ambient_sound();
                let msg = if setting == crate::settings::AmbientSoundSetting::Off {
                    "伴随白噪音已关闭".to_string()
                } else if effective == whisker_platform::sound::AmbientSoundKind::Off {
                    format!(
                        "伴随白噪音已设为「{}」（当前静默态不发声）",
                        setting.label()
                    )
                } else {
                    format!("伴随白噪音：{}（柔和轻音伴随中）", setting.label())
                };
                self.say_menu_note(msg, now, 3000);
            }
            ContextAction::CycleAmbientVolume => {
                self.mutate_setting(|s| {
                    s.ambient_volume =
                        crate::settings::next_ambient_volume_preset(s.ambient_volume);
                });
                self.sync_ambient_audio();
                let vol = self.settings.ambient_volume;
                let label = crate::settings::ambient_volume_preset_label(vol);
                self.say_menu_note(format!("白噪音音量：{label}（{vol}%）"), now, 2600);
            }
            ContextAction::ToggleAmbientFollowPomodoro => {
                self.mutate_setting(|s| s.ambient_follow_pomodoro = !s.ambient_follow_pomodoro);
                self.sync_ambient_audio();
                let msg = if self.settings.ambient_follow_pomodoro {
                    "专注自动伴随音已开：番茄钟专注时自动轻声陪你"
                } else {
                    "专注自动伴随音已关"
                };
                self.say_menu_note(msg.to_string(), now, 2800);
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
