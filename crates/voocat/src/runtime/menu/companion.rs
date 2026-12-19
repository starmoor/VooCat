//! 右键菜单中的陪伴与日常交互项（番茄钟、今日回顾、逗猫激光红点、钻纸箱躲猫猫、丢毛线球、投喂零食、今日便签与「我的猫咪」档案入口）。

use std::io;

use whisker_core::{
    event::{Event, PeekBoxCommand, TreatKind, WeatherKind, YarnCommand},
    gaze::CoverPhase,
    pomodoro::{PomodoroCommand, PomodoroPhase, PomodoroStatus},
    time::{MonoMs, local_parts},
};

use crate::settings::AppSettings;

use super::{App, CompanionMenuState, ContextAction, check_label};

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

/// 追加番茄钟、今日回顾、互动玩具、环境演出、桌面微天气、投喂零食、拍贴纸、今日便签与「我的猫咪…」菜单项。
pub(super) fn append_companion_items(
    items: &mut Vec<(String, Option<ContextAction>)>,
    settings: &AppSettings,
    pomodoro: &PomodoroStatus,
    state: CompanionMenuState,
) {
    match pomodoro.phase {
        PomodoroPhase::Idle => {
            let cfg = settings.pomodoro_config();
            items.push((
                format!("开始番茄钟（{}/{}）", cfg.focus_mins, cfg.break_mins),
                Some(ContextAction::PomodoroStart),
            ));
        }
        PomodoroPhase::Focus | PomodoroPhase::Break => {
            let phase_state = if pomodoro.paused {
                "已暂停"
            } else if pomodoro.phase == PomodoroPhase::Focus {
                "专注中"
            } else {
                "休息中"
            };
            items.push((
                format!("番茄钟：{phase_state} {}", pomodoro.remaining_label),
                None,
            ));
            if pomodoro.paused {
                items.push((
                    "恢复番茄钟".to_string(),
                    Some(ContextAction::PomodoroResume),
                ));
            } else {
                items.push(("暂停番茄钟".to_string(), Some(ContextAction::PomodoroPause)));
            }
            items.push((
                "跳过当前阶段".to_string(),
                Some(ContextAction::PomodoroSkip),
            ));
            items.push(("结束番茄钟".to_string(), Some(ContextAction::PomodoroStop)));
        }
    }
    let quick_timer_label = match state.quick_timer_remaining_mins {
        Some(mins) => format!("取消喝水歇眼闹钟（剩 {mins} 分钟）"),
        None => "喝水歇眼闹钟（15 分钟）".to_string(),
    };
    items.push((quick_timer_label, Some(ContextAction::ToggleQuickTimer)));
    items.push(("今日回顾".to_string(), Some(ContextAction::DailyReview)));
    items.push(("本周陪伴周报".to_string(), Some(ContextAction::WeeklyRecap)));
    items.push((
        check_label(state.laser_active, "逗猫模式（激光红点）"),
        Some(ContextAction::ToggleLaser),
    ));
    items.push((
        check_label(state.peek_box_active, "钻纸箱躲猫猫"),
        Some(ContextAction::TogglePeekBox),
    ));
    items.push((
        check_label(state.yarn_active, "丢毛线球"),
        Some(ContextAction::ToggleYarnBall),
    ));
    items.push((
        check_label(state.sunbath_active, "晒太阳打盹"),
        Some(ContextAction::ToggleSunbath),
    ));
    items.push((
        check_label(state.scratch_active, "猫抓板解压"),
        Some(ContextAction::ToggleScratch),
    ));
    let nest_label = if state.nest_placed {
        "收回小猫窝"
    } else {
        "放置小猫窝"
    };
    items.push((nest_label.to_string(), Some(ContextAction::ToggleNest)));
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
    items.push((
        "一起喝水打卡".to_string(),
        Some(ContextAction::DrinkTogether),
    ));
    items.push(("喂小鱼干".to_string(), Some(ContextAction::FeedFish)));
    items.push(("喂猫条".to_string(), Some(ContextAction::FeedTube)));
    items.push(("拍一张贴纸".to_string(), Some(ContextAction::ExportSticker)));
    items.push(("今日便签…".to_string(), Some(ContextAction::StickyNotes)));
    items.push(("我的猫咪…".to_string(), Some(ContextAction::PetProfile)));
}

impl App {
    /// 执行番茄钟、今日回顾、逗猫激光红点、钻纸箱躲猫猫与「我的猫咪…」动作；未命中则返回 `Ok(false)`。
    pub(super) fn handle_companion_action(
        &mut self,
        action: ContextAction,
        now: MonoMs,
    ) -> io::Result<bool> {
        match action {
            ContextAction::PomodoroStart => {
                let cfg = self.settings.pomodoro_config();
                self.world.note_mono(now);
                self.feed(vec![Event::Pomodoro(PomodoroCommand::Start(cfg))])?;
                self.sync_ambient_audio();
                self.say_menu_note(
                    format!("番茄钟开始：专注 {} 分钟，我安静陪你", cfg.focus_mins),
                    now,
                    3200,
                );
            }
            ContextAction::PomodoroPause => {
                self.world.note_mono(now);
                self.feed(vec![Event::Pomodoro(PomodoroCommand::Pause)])?;
                self.sync_ambient_audio();
                let st = self.world.pomodoro_status(now);
                self.say_menu_note(
                    format!("番茄钟已暂停，还剩 {}", st.remaining_label),
                    now,
                    2800,
                );
            }
            ContextAction::PomodoroResume => {
                self.world.note_mono(now);
                self.feed(vec![Event::Pomodoro(PomodoroCommand::Resume)])?;
                self.sync_ambient_audio();
                let st = self.world.pomodoro_status(now);
                self.say_menu_note(
                    format!("继续番茄钟，还剩 {}", st.remaining_label),
                    now,
                    2800,
                );
            }
            ContextAction::PomodoroSkip => {
                self.world.note_mono(now);
                self.feed(vec![Event::Pomodoro(PomodoroCommand::Skip)])?;
                self.sync_ambient_audio();
                let st = self.world.pomodoro_status(now);
                let phase = if st.phase == PomodoroPhase::Break {
                    "休息"
                } else {
                    "专注"
                };
                self.say_menu_note(
                    format!("切到{phase}阶段（{}）", st.remaining_label),
                    now,
                    3000,
                );
            }
            ContextAction::PomodoroStop => {
                self.world.note_mono(now);
                self.feed(vec![Event::Pomodoro(PomodoroCommand::Stop)])?;
                self.sync_ambient_audio();
                self.say_menu_note("番茄钟已结束，辛苦啦".to_string(), now, 2800);
            }
            ContextAction::ToggleQuickTimer => {
                self.world.note_mono(now);
                if self.world.quick_timer_status(now).active {
                    self.feed(vec![Event::CancelQuickTimer])?;
                    self.say_menu_note("喝水歇眼闹钟已取消".to_string(), now, 2600);
                } else {
                    self.feed(vec![Event::StartQuickTimer {
                        minutes: 15,
                        label: "喝口水歇歇眼~".to_string(),
                    }])?;
                    self.say_menu_note(
                        "喝水歇眼闹钟已定好：15 分钟后提醒你喝口水歇歇眼".to_string(),
                        now,
                        3000,
                    );
                }
            }
            ContextAction::DailyReview => self.show_daily_review(now),
            ContextAction::WeeklyRecap => self.show_weekly_recap(now),
            ContextAction::ToggleLaser => {
                let want = !self.world.laser_active();
                self.world.note_mono(now);
                self.feed(vec![Event::LaserMode(want)])?;
                let msg = if want {
                    if self.world.laser_active() {
                        "激光红点已开，晃晃鼠标逗我玩吧"
                    } else {
                        "当前处于免打扰或专注门控，暂时不能开激光红点"
                    }
                } else {
                    "收起激光红点啦"
                };
                self.say_menu_note(msg.to_string(), now, 2800);
            }
            ContextAction::TogglePeekBox => {
                let want = !self.world.peek_box_active();
                self.world.note_mono(now);
                let cmd = if want {
                    PeekBoxCommand::Start
                } else {
                    PeekBoxCommand::Stop
                };
                self.feed(vec![Event::PeekBox(cmd)])?;
                let msg = if want {
                    if self.world.peek_box_active() {
                        "钻进纸箱啦，戳戳箱子看看我"
                    } else {
                        "当前处于免打扰、逗猫或专注门控，暂时不能钻纸箱"
                    }
                } else {
                    "从纸箱里出来啦"
                };
                self.say_menu_note(msg.to_string(), now, 2800);
            }
            ContextAction::ToggleYarnBall => {
                let want = self.world.yarn_visual_state().is_none();
                self.world.note_mono(now);
                let cmd = if want {
                    YarnCommand::Spawn
                } else {
                    YarnCommand::Stop
                };
                self.feed(vec![Event::YarnBall(cmd)])?;
                let msg = if want {
                    if self.world.yarn_visual_state().is_some() {
                        "毛线球滚过来啦，我去追着拍两下"
                    } else {
                        "当前处于免打扰或专注门控，暂时不能玩毛线球"
                    }
                } else {
                    "收起毛线球啦"
                };
                self.say_menu_note(msg.to_string(), now, 2800);
            }
            ContextAction::ToggleSunbath => {
                let active = self.world.env_act_status().sunbath_active;
                self.world.note_mono(now);
                if active {
                    self.feed(vec![Event::StopEnvAct])?;
                    self.say_menu_note("伸个懒腰，晒完太阳啦".to_string(), now, 2600);
                } else {
                    self.feed(vec![Event::Sunbath])?;
                    let msg = if self.world.env_act_status().sunbath_active {
                        "窗边好暖和，眯一会儿晒太阳"
                    } else {
                        "当前处于免打扰或专注门控，暂时不能晒太阳"
                    };
                    self.say_menu_note(msg.to_string(), now, 2800);
                }
            }
            ContextAction::ToggleScratch => {
                let active = self.world.env_act_status().scratch_active;
                self.world.note_mono(now);
                if active {
                    self.feed(vec![Event::StopEnvAct])?;
                    self.say_menu_note("收爪啦，猫抓板放回原位".to_string(), now, 2600);
                } else {
                    self.feed(vec![Event::ScratchBreak])?;
                    let msg = if self.world.env_act_status().scratch_active {
                        "嚓嚓嚓，挠两下猫抓板解解压"
                    } else {
                        "当前处于免打扰或专注门控，暂时不能挠猫抓板"
                    };
                    self.say_menu_note(msg.to_string(), now, 2800);
                }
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
            ContextAction::DrinkTogether => {
                if !self.world.is_onboarding()
                    && !self.world.is_departing()
                    && !self.world.perception().password_focus
                    && self.world.cover_phase() == CoverPhase::Off
                {
                    self.world.note_mono(now);
                    self.feed(vec![Event::DrinkTogether])?;
                    self.say_menu_note("干杯！一起喝口水歇歇吧喵".to_string(), now, 3000);
                }
            }
            ContextAction::FeedFish => self.trigger_feed_treat(TreatKind::Fish, now)?,
            ContextAction::FeedTube => self.trigger_feed_treat(TreatKind::Tube, now)?,
            ContextAction::ExportSticker => match self.export_transparent_sticker(now) {
                Ok(Some(path)) => {
                    self.logger
                        .info("sticker", &format!("已导出透明贴纸：{}", path.display()));
                    self.say_menu_note("咔嚓！贴纸已保存到 stickers 文件夹".to_string(), now, 3200);
                }
                Ok(None) => {}
                Err(e) => {
                    self.logger
                        .warn("sticker", &format!("导出透明贴纸失败：{e}"));
                    self.say_menu_note("贴纸保存失败，请稍后再试".to_string(), now, 3200);
                }
            },
            ContextAction::StickyNotes => self.open_sticky_notes(),
            ContextAction::PetProfile => self.open_pet_profile(),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 投喂小鱼干或猫条：开箱/退场/密码框/隐私遮挡门控下静默拦截，否则派发 `Event::FeedTreat` 触发演出与咀嚼音效。
    fn trigger_feed_treat(&mut self, kind: TreatKind, now: MonoMs) -> io::Result<()> {
        if self.world.is_onboarding()
            || self.world.is_departing()
            || self.world.perception().password_focus
            || self.world.cover_phase() != CoverPhase::Off
        {
            return Ok(());
        }
        self.world.note_mono(now);
        self.feed(vec![Event::FeedTreat(kind)])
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

    /// 聚合当天已落盘的匿名化专注记录，通过宠物气泡展示简短猫咪口吻的今日回顾。
    fn show_daily_review(&mut self, now: MonoMs) {
        let msg = self.today_review_headline(now);
        self.say_menu_note(msg, now, 5200);
    }

    /// 汇总最近 7 天脱敏焦点记录与运行期互动里程碑，通过隐私门控气泡展示陪伴周报。
    fn show_weekly_recap(&mut self, now: MonoMs) {
        let offset = self.local_offset(now);
        let (today, _) = local_parts(self.clock.unix(), offset);
        let mut spans = Vec::new();
        let opened_log = if self.usage_log.is_none() {
            let dir = self.dirs.shared_dir().join("usage");
            if dir.exists() {
                crate::usage_log::UsageLog::open(dir).ok()
            } else {
                None
            }
        } else {
            None
        };
        let log_ref = self.usage_log.as_ref().or(opened_log.as_ref());
        if let Some(log) = log_ref {
            for delta in 0..7u32 {
                let day = whisker_core::time::LocalDay(today.0.saturating_sub(delta));
                if let Ok((day_spans, _)) = log.read(day) {
                    spans.extend(day_spans);
                }
            }
        }
        let milestones = self.world.milestone_snapshot();
        let pedometer = self.world.pedometer_snapshot();
        let recap: crate::usage_summary::WeeklyRecap =
            crate::usage_summary::summarize_week("近7天".to_string(), &spans, milestones, offset);
        let mut text = crate::usage_summary::format_weekly_recap(&recap);
        if let Some(pedo) = crate::usage_summary::WeeklyRecap::pedometer_highlight(
            pedometer.steps_today,
            pedometer.window_jumps_today,
        ) {
            text.push(' ');
            text.push_str(&pedo);
        }
        self.say_menu_note(text, now, 6200);
    }

    /// 读取今日使用记录并返回简短猫咪口吻摘要，供今日回顾气泡与「我的猫咪」成长卡片共用。
    pub(in crate::runtime) fn today_review_headline(&mut self, now: MonoMs) -> String {
        let offset = self.local_offset(now);
        let (day, _) = local_parts(self.clock.unix(), offset);
        let spans = if let Some(log) = &self.usage_log {
            log.read(day).map(|(s, _)| s)
        } else {
            let dir = self.dirs.shared_dir().join("usage");
            if dir.exists() {
                crate::usage_log::UsageLog::open(dir).and_then(|log| log.read(day).map(|(s, _)| s))
            } else {
                Ok(Vec::new())
            }
        };
        match spans {
            Ok(list) => crate::usage_summary::summarize_day(day, &list, offset).headline,
            Err(e) => {
                self.logger
                    .warn("menu", &format!("读取今日使用记录失败：{e}"));
                "今天还没翻到使用记录，晚点再帮你看看。".to_string()
            }
        }
    }
}
