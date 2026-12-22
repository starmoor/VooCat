//! 宠物右键上下文菜单构建与调试选项分发（按重要性分为对话、照顾玩耍、专注陪伴与档案系统四级）。
//! 子模块导航：陪伴与日常交互项（番茄钟、今日回顾、追逐游戏、我的猫咪）`companion`；移动跳跃、气泡门控、窗口刷新与设置落盘辅助 `actions`。

mod actions;
mod companion;

use std::io;

use whisker_core::{
    behavior::Behavior,
    event::Event,
    gaze::GazeMode,
    pomodoro::PomodoroStatus,
    terrain::SurfaceId,
    time::MonoMs,
    world::{MENU_DEBUG, MENU_QUIT, MENU_SETTINGS},
};

use crate::settings::AppSettings;

use super::App;

/// 验证期间暂时隐藏 `MENU_ACTIONS`（摸摸头/喂食/喂水/玩一会儿/给零食）；
/// 照顾逻辑仍保留在 `whisker-core` 与 `sim-action` 中，验证结束后删去调试项即可恢复。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) enum ContextAction {
    ToggleDnd,
    PomodoroStart,
    PomodoroPause,
    PomodoroResume,
    PomodoroSkip,
    PomodoroStop,
    TogglePomodoroMini,
    StartMiddayNap,
    StartGoodnight,
    CancelWindDown,
    DailyReview,
    WeeklyRecap,
    ToggleLaser,
    TogglePeekBox,
    ToggleYarnBall,
    ToggleSunbath,
    ToggleScratch,
    ToggleBreathingGuide,
    ToggleNest,
    ToggleDeskPlant,
    WaterDeskPlant,
    ResetProps,
    TriggerPawprints,
    DrinkTogether,
    CycleDailyMood,
    FeedFish,
    FeedTube,
    ExportSticker,
    StickyNotes,
    PetProfile,
    QuickChat,
    #[cfg(test)]
    ShowStatus,
    Core(usize),
}

/// 右键陪伴菜单展示所需的只读运行期交互开关快照。
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct CompanionMenuState {
    pub(super) laser_active: bool,
    pub(super) yarn_active: bool,
}

impl CompanionMenuState {
    #[cfg(test)]
    pub(super) fn from_world(world: &whisker_core::world::World) -> Self {
        Self {
            laser_active: world.laser_active(),
            yarn_active: world.yarn_visual_state().is_some(),
        }
    }

    pub(super) fn from_world_at(world: &whisker_core::world::World, _now: MonoMs) -> Self {
        Self {
            laser_active: world.laser_active(),
            yarn_active: world.yarn_visual_state().is_some(),
        }
    }
}

pub(super) fn check_label(checked: bool, label: &str) -> String {
    if checked {
        format!("[x] {label}")
    } else {
        label.to_string()
    }
}

/// 按重要性与使用意图分层组装右键主菜单（默认迷你浮窗与收尾仪式未开启；兼容既有单测）。
#[cfg(test)]
pub(super) fn build_context_menu(
    settings: &AppSettings,
    pomodoro: &PomodoroStatus,
    state: CompanionMenuState,
) -> Vec<(String, Option<ContextAction>)> {
    build_context_menu_with(settings, pomodoro, state, false, false)
}

/// 按重要性与使用意图分层组装右键主菜单（含「迷你计时浮窗」勾选与收尾仪式入口）。
pub(super) fn build_context_menu_with(
    settings: &AppSettings,
    pomodoro: &PomodoroStatus,
    state: CompanionMenuState,
    pomodoro_mini_open: bool,
    wind_down_active: bool,
) -> Vec<(String, Option<ContextAction>)> {
    let mut items = vec![
        // 第一层：核心对话
        ("聊一句…".to_string(), Some(ContextAction::QuickChat)),
        ("-".to_string(), None),
        // 第二层：照顾与玩耍
        ("喂小鱼干".to_string(), Some(ContextAction::FeedFish)),
        ("喂猫条".to_string(), Some(ContextAction::FeedTube)),
        ("一起喝口水".to_string(), Some(ContextAction::DrinkTogether)),
        (
            check_label(state.laser_active, "追逐游戏"),
            Some(ContextAction::ToggleLaser),
        ),
        (
            check_label(state.yarn_active, "丢毛线球"),
            Some(ContextAction::ToggleYarnBall),
        ),
        ("-".to_string(), None),
    ];
    // 第三层：专注与效率陪伴
    companion::append_pomodoro_items(&mut items, settings, pomodoro);
    items.push((
        check_label(pomodoro_mini_open, "迷你计时浮窗"),
        Some(ContextAction::TogglePomodoroMini),
    ));
    if wind_down_active {
        items.push((
            "结束收尾仪式".to_string(),
            Some(ContextAction::CancelWindDown),
        ));
    } else {
        items.extend([
            (
                "午间小憩（3 分钟）".to_string(),
                Some(ContextAction::StartMiddayNap),
            ),
            (
                "晚安仪式（3 分钟）".to_string(),
                Some(ContextAction::StartGoodnight),
            ),
        ]);
    }
    items.extend([
        ("今日便签…".to_string(), Some(ContextAction::StickyNotes)),
        ("今日回顾".to_string(), Some(ContextAction::DailyReview)),
        (
            check_label(settings.do_not_disturb, "免打扰（固定空白区）"),
            Some(ContextAction::ToggleDnd),
        ),
        ("-".to_string(), None),
        // 第四层：档案与系统
        ("我的猫咪…".to_string(), Some(ContextAction::PetProfile)),
    ]);
    if settings.show_debug_menu {
        items.push((
            "调试面板…".to_string(),
            Some(ContextAction::Core(MENU_DEBUG)),
        ));
    }
    items.extend([
        (
            "设置…".to_string(),
            Some(ContextAction::Core(MENU_SETTINGS)),
        ),
        (
            "退出 VooCat".to_string(),
            Some(ContextAction::Core(MENU_QUIT)),
        ),
    ]);
    items
}

#[cfg(test)]
pub(super) fn index_of(action: ContextAction) -> usize {
    let target = match action {
        ContextAction::ShowStatus => ContextAction::PomodoroStart,
        other => other,
    };
    let idle = whisker_core::pomodoro::Pomodoro::default().status(MonoMs(0));
    build_context_menu(
        &AppSettings::default(),
        &idle,
        CompanionMenuState::default(),
    )
    .iter()
    .position(|(_, act)| *act == Some(target))
    .expect("菜单项必须存在")
}

impl App {
    /// 弹出宠物右键菜单并执行对应动作。
    pub(super) fn open_context_menu(&mut self) -> io::Result<()> {
        let menu_now = self.clock.mono();
        let pomodoro = self.world.pomodoro_status(menu_now);
        let state = CompanionMenuState::from_world_at(&self.world, menu_now);
        let entries = build_context_menu_with(
            &self.settings,
            &pomodoro,
            state,
            self.is_pomodoro_mini_open(),
            self.is_wind_down_active(menu_now),
        );
        let labels: Vec<&str> = entries.iter().map(|(text, _)| text.as_str()).collect();
        let opened = std::time::Instant::now();
        let picked = match self.surface.as_mut() {
            Some(surface) => surface.popup_menu(&labels)?,
            None => None,
        };
        self.modal_time += opened.elapsed();
        let Some(action) = picked.and_then(|i| entries.get(i)).and_then(|(_, a)| *a) else {
            return Ok(());
        };
        let now = self.clock.mono();
        if let ContextAction::Core(item) = action {
            self.feed(vec![Event::Menu { item, now }])?;
            return Ok(());
        }
        if self.world.is_onboarding() {
            self.logger.info("menu", "开箱流程中忽略调试菜单操作");
            return Ok(());
        }
        if self.world.is_departing() {
            self.logger.info("menu", "退出演出期间忽略非核心菜单操作");
            return Ok(());
        }
        if self.handle_companion_action(action, now)? {
            self.maybe_update_debug_window(now, true);
            return Ok(());
        }
        match action {
            ContextAction::Core(_)
            | ContextAction::PomodoroStart
            | ContextAction::PomodoroPause
            | ContextAction::PomodoroResume
            | ContextAction::PomodoroSkip
            | ContextAction::PomodoroStop
            | ContextAction::DailyReview
            | ContextAction::WeeklyRecap
            | ContextAction::ToggleLaser
            | ContextAction::TogglePeekBox
            | ContextAction::ToggleYarnBall
            | ContextAction::ToggleSunbath
            | ContextAction::ToggleScratch
            | ContextAction::ToggleBreathingGuide
            | ContextAction::ToggleNest
            | ContextAction::ToggleDeskPlant
            | ContextAction::WaterDeskPlant
            | ContextAction::ResetProps
            | ContextAction::TriggerPawprints
            | ContextAction::DrinkTogether
            | ContextAction::CycleDailyMood
            | ContextAction::FeedFish
            | ContextAction::FeedTube
            | ContextAction::ExportSticker
            | ContextAction::StickyNotes
            | ContextAction::PetProfile => unreachable!(),
            ContextAction::TogglePomodoroMini => self.toggle_pomodoro_mini_window(now),
            ContextAction::StartMiddayNap => {
                self.start_wind_down(whisker_core::world::WindDownKind::MiddayNap, None, now)?;
            }
            ContextAction::StartGoodnight => {
                self.start_wind_down(whisker_core::world::WindDownKind::Goodnight, None, now)?;
            }
            ContextAction::CancelWindDown => {
                self.cancel_wind_down(now)?;
            }
            ContextAction::ToggleDnd => {
                let _ = self.refresh_windows_for_menu(now);
                self.mutate_setting(|s| s.do_not_disturb = !s.do_not_disturb);
                self.sync_ambient_audio();
                let msg = if self.settings.do_not_disturb {
                    if self.world.behavior() == Behavior::Drop {
                        "免打扰已开，正落回地面后固定".to_string()
                    } else if let Some((l, r)) = self.world.dnd_blank_span() {
                        format!("免打扰已开，空白区 {l}..{r}")
                    } else {
                        "免打扰已开，当前原地静止".to_string()
                    }
                } else {
                    let _ = self.refresh_windows_for_menu(now);
                    "免打扰已关".to_string()
                };
                self.say_menu_note(msg, now, 3000);
            }
            ContextAction::QuickChat => self.open_quick_chat(),
            #[cfg(test)]
            ContextAction::ShowStatus => {
                let note = self.format_runtime_status_note(now);
                self.say_menu_note(note, now, 4500);
            }
        }
        self.maybe_update_debug_window(now, true);
        Ok(())
    }

    /// 汇总支撑面、窗台数、眼神模式与免打扰摘要，供调试动作与状态气泡复用。
    pub(in crate::runtime) fn format_runtime_status_note(&mut self, now: MonoMs) -> String {
        let _ = self.refresh_windows_for_menu(now);
        let sup = match self.world.support() {
            Some(SurfaceId::WorkFloor(_)) => "地面",
            Some(SurfaceId::WindowTop { .. }) => "窗顶",
            None => "空中",
        };
        let wins = self
            .world
            .terrain()
            .platforms()
            .iter()
            .filter(|p| !p.id.is_work_floor())
            .count();
        let gm = match self.world.gaze_mode() {
            GazeMode::Action => "动作",
            GazeMode::Cursor => "鼠标",
        };
        let gt = self.world.gaze_target().as_str();
        let dnd = if self.world.do_not_disturb() {
            self.world
                .dnd_blank_span()
                .map_or_else(|| "原地".to_string(), |(l, r)| format!("{l}..{r}"))
        } else {
            "关".to_string()
        };
        format!("{sup}｜窗台{wins}｜眼:{gm}({gt})｜免打扰:{dnd}")
    }
}
