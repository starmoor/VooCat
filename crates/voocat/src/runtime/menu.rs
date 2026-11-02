//! 宠物右键上下文菜单构建与调试选项分发（当前验证期暂隐藏喂食等照顾项）。

use std::io;

use whisker_core::{
    behavior::{Behavior, WanderFrequency},
    event::Event,
    gaze::GazeMode,
    terrain::SurfaceId,
    time::MonoMs,
    world::{MENU_DEBUG, MENU_QUIT, MENU_REPLAY_ONBOARD, MENU_SETTINGS},
};

use crate::settings::AppSettings;

use super::App;

/// 验证期间暂时隐藏 `MENU_ACTIONS`（摸摸头/喂食/喂水/玩一会儿/给零食）；
/// 照顾逻辑仍保留在 `whisker-core` 与 `sim-action` 中，验证结束后删去调试项即可恢复。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ContextAction {
    ToggleDnd,
    CycleWander,
    QuickChat,
    WalkLeft,
    WalkRight,
    JumpWindow,
    JumpHighest,
    JumpFloor,
    ShowStatus,
    Core(usize),
}

fn check_label(checked: bool, label: &str) -> String {
    if checked {
        format!("[x] {label}")
    } else {
        label.to_string()
    }
}

/// 按当前设置组装右键菜单文案与动作映射；`None` 对应 `"-"` 分隔线。
pub(super) fn build_context_menu(settings: &AppSettings) -> Vec<(String, Option<ContextAction>)> {
    vec![
        (
            check_label(settings.do_not_disturb, "免打扰（固定空白区）"),
            Some(ContextAction::ToggleDnd),
        ),
        (
            format!("散步频率：{}", settings.wander.label()),
            Some(ContextAction::CycleWander),
        ),
        ("-".to_string(), None),
        (
            "往左走（测避障）".to_string(),
            Some(ContextAction::WalkLeft),
        ),
        (
            "往右走（测避障）".to_string(),
            Some(ContextAction::WalkRight),
        ),
        ("跳上/切换窗口".to_string(), Some(ContextAction::JumpWindow)),
        ("连跳到最高窗".to_string(), Some(ContextAction::JumpHighest)),
        ("跳回地面".to_string(), Some(ContextAction::JumpFloor)),
        ("查看当前状态".to_string(), Some(ContextAction::ShowStatus)),
        ("-".to_string(), None),
        ("聊一句…".to_string(), Some(ContextAction::QuickChat)),
        (
            "调试面板…".to_string(),
            Some(ContextAction::Core(MENU_DEBUG)),
        ),
        (
            "再看一次开箱".to_string(),
            Some(ContextAction::Core(MENU_REPLAY_ONBOARD)),
        ),
        (
            "设置…".to_string(),
            Some(ContextAction::Core(MENU_SETTINGS)),
        ),
        (
            "退出 VooCat".to_string(),
            Some(ContextAction::Core(MENU_QUIT)),
        ),
    ]
}

fn next_wander(cur: WanderFrequency) -> WanderFrequency {
    match cur {
        WanderFrequency::Rare => WanderFrequency::Normal,
        WanderFrequency::Normal => WanderFrequency::Off,
        WanderFrequency::Off => WanderFrequency::Rare,
    }
}

#[cfg(test)]
pub(super) fn index_of(action: ContextAction) -> usize {
    build_context_menu(&AppSettings::default())
        .iter()
        .position(|(_, act)| *act == Some(action))
        .expect("菜单项必须存在")
}

impl App {
    /// 弹出宠物右键调试菜单并执行对应动作。
    pub(super) fn open_context_menu(&mut self) -> io::Result<()> {
        let entries = build_context_menu(&self.settings);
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
        match action {
            ContextAction::Core(_) => unreachable!(),
            ContextAction::ToggleDnd => {
                let _ = self.refresh_windows_for_menu(now);
                self.mutate_setting(|s| s.do_not_disturb = !s.do_not_disturb);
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
            ContextAction::CycleWander => {
                self.mutate_setting(|s| s.wander = next_wander(s.wander));
                let msg = format!("散步频率：{}", self.settings.wander.label());
                self.say_menu_note(msg, now, 2600);
            }
            ContextAction::QuickChat => self.open_quick_chat(),
            ContextAction::WalkLeft => {
                if let Err(msg) = self.trigger_walk(-1, now) {
                    self.say_menu_note(msg, now, 3000);
                }
            }
            ContextAction::WalkRight => {
                if let Err(msg) = self.trigger_walk(1, now) {
                    self.say_menu_note(msg, now, 3000);
                }
            }
            ContextAction::JumpWindow => match self.trigger_jump_window(now) {
                Ok(note) => self.say_if_unmasked(note, now, 2200),
                Err(msg) => self.say_menu_note(msg, now, 3000),
            },
            ContextAction::JumpHighest => match self.trigger_jump_highest(now) {
                Ok(note) => self.say_if_unmasked(note, now, 2400),
                Err(msg) => self.say_menu_note(msg, now, 3000),
            },
            ContextAction::JumpFloor => match self.trigger_jump_floor(now) {
                Ok(note) => self.say_if_unmasked(note, now, 2000),
                Err(msg) => self.say_menu_note(msg, now, 2800),
            },
            ContextAction::ShowStatus => {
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
                self.say_menu_note(
                    format!("{sup}｜窗台{wins}｜眼:{gm}({gt})｜免打扰:{dnd}"),
                    now,
                    4500,
                );
            }
        }
        self.maybe_update_debug_window(now, true);
        Ok(())
    }

    /// 向指定水平方向走一段（负左正右），供右键菜单与调试面板复用。
    pub(super) fn trigger_walk(&mut self, dir: i8, now: MonoMs) -> Result<String, String> {
        let _ = self.refresh_windows_for_menu(now);
        let label = if dir < 0 { "左" } else { "右" };
        let cur_x = self.world.pos.x;
        match self.world.request_walk(dir, now) {
            Ok(target_x) => {
                if self.world.behavior() == Behavior::Jump || self.world.is_jump_approaching() {
                    self.reset_fast_poll();
                    self.logger.info(
                        "menu",
                        &format!("触发向{label}跳离窗口：x={cur_x}→{target_x}"),
                    );
                    Ok(format!("向{label}跳离窗口：x={cur_x}→{target_x}"))
                } else {
                    self.logger
                        .info("menu", &format!("触发向{label}走：x={cur_x}→{target_x}"));
                    Ok(format!("向{label}走：x={cur_x}→{target_x}"))
                }
            }
            Err(msg) => Err(msg.to_string()),
        }
    }

    /// 自动跳上或切换窗口，供右键菜单与调试面板复用。
    pub(super) fn trigger_jump_window(&mut self, now: MonoMs) -> Result<String, String> {
        let _ = self.refresh_windows_for_menu(now);
        match self.world.request_jump_route(None, now) {
            Ok(route) => {
                self.reset_fast_poll();
                let first = route.first();
                let last = route.last();
                let hops = route.len();
                self.logger.info(
                    "menu",
                    &format!(
                        "触发跳跃：hops={hops} takeoff_x={} land=({}, {})",
                        first.takeoff_x, last.land_x, last.land_y
                    ),
                );
                if hops > 1 {
                    Ok(format!(
                        "连跳（{hops} 跳）→({}, {})",
                        last.land_x, last.land_y
                    ))
                } else {
                    Ok(format!("起跳→({}, {})", last.land_x, last.land_y))
                }
            }
            Err(msg) => Err(msg.to_string()),
        }
    }

    /// 连跳到当前可达的最高窗口，供右键菜单与调试面板复用。
    pub(super) fn trigger_jump_highest(&mut self, now: MonoMs) -> Result<String, String> {
        let _ = self.refresh_windows_for_menu(now);
        match self.world.request_jump_highest(now) {
            Ok(route) => {
                self.reset_fast_poll();
                let last = route.last();
                let hops = route.len();
                self.logger.info(
                    "menu",
                    &format!(
                        "触发连跳最高窗：hops={hops} land=({}, {})",
                        last.land_x, last.land_y
                    ),
                );
                if hops > 1 {
                    Ok(format!(
                        "连跳最高窗（{hops} 跳）→({}, {})",
                        last.land_x, last.land_y
                    ))
                } else {
                    Ok(format!("跳上最高窗→({}, {})", last.land_x, last.land_y))
                }
            }
            Err(msg) => Err(msg.to_string()),
        }
    }

    /// 供调试面板调用：按方向跳上（最近更高窗）或跳下（优先较低窗顶，其次地面）。
    pub(super) fn trigger_jump_direction(
        &mut self,
        up: bool,
        now: MonoMs,
    ) -> Result<String, String> {
        let _ = self.refresh_windows_for_menu(now);
        let dir = if up { "跳上" } else { "跳下" };
        match self.world.request_jump_direction(up, now) {
            Ok(route) => {
                self.reset_fast_poll();
                let last = route.last();
                let hops = route.len();
                self.logger.info(
                    "menu",
                    &format!(
                        "触发{dir}：hops={hops} land=({}, {})",
                        last.land_x, last.land_y
                    ),
                );
                if hops > 1 {
                    Ok(format!(
                        "{dir}（{hops} 跳）→({}, {})",
                        last.land_x, last.land_y
                    ))
                } else {
                    Ok(format!("{dir}→({}, {})", last.land_x, last.land_y))
                }
            }
            Err(msg) => {
                let shown = if !up && self.world.support().is_some_and(SurfaceId::is_work_floor) {
                    "当前已在地面"
                } else {
                    msg.message()
                };
                Err(shown.to_string())
            }
        }
    }

    /// 跳回工作区地面，供右键菜单与调试面板复用。
    pub(super) fn trigger_jump_floor(&mut self, now: MonoMs) -> Result<String, String> {
        let _ = self.refresh_windows_for_menu(now);
        match self.world.request_jump_route(Some(0), now) {
            Ok(route) => {
                self.reset_fast_poll();
                let last = route.last();
                let hops = route.len();
                self.logger.info(
                    "menu",
                    &format!(
                        "触发跳回地面：hops={hops} land=({}, {})",
                        last.land_x, last.land_y
                    ),
                );
                if hops > 1 {
                    Ok(format!("跳回地面（{hops} 跳）"))
                } else {
                    Ok("跳回地面".to_string())
                }
            }
            Err(msg) => {
                let shown = if self.world.support().is_some_and(SurfaceId::is_work_floor) {
                    "当前已在地面"
                } else {
                    msg.message()
                };
                Err(shown.to_string())
            }
        }
    }

    fn say_if_unmasked(&mut self, msg: String, now: MonoMs, ms: u64) {
        if self.world.is_onboarding()
            || self.world.is_departing()
            || self.world.perception().password_focus
            || self.world.cover_phase() != whisker_core::gaze::CoverPhase::Off
        {
            return;
        }
        self.world.say(msg, now, ms);
    }

    fn say_menu_note(&mut self, msg: String, now: MonoMs, ms: u64) {
        self.logger.info("menu", &msg);
        self.say_if_unmasked(msg, now, ms);
    }

    /// 非注入状态下立刻刷新一次真实窗口快照，返回是否成功（注入模式下直接返回 `true`）。
    pub(super) fn refresh_windows_for_menu(&mut self, now: MonoMs) -> bool {
        if self.windows_override.is_some() {
            return true;
        }
        self.world.note_mono(now);
        match self.snapshot() {
            Ok(list) => {
                self.snapshot_warned = false;
                self.pending_real_snapshot = false;
                self.last_snapshot = now;
                if let Err(e) = self.feed(vec![Event::Windows(list)]) {
                    self.logger
                        .warn("menu", &format!("刷新窗口快照后派发失败：{e}"));
                    return false;
                }
                true
            }
            Err(e) => {
                self.logger
                    .warn("menu", &format!("菜单触发前刷新窗口快照失败：{e}"));
                false
            }
        }
    }

    /// 先读盘保留外部未修改字段（损坏时隔离留证），更新单项后落盘并同步到内核。
    pub(super) fn mutate_setting(&mut self, edit: impl FnOnce(&mut AppSettings)) {
        let mut next = match crate::settings::load(&self.dirs) {
            Ok(s) => s,
            Err(e) => {
                let kept = if e.kind() == io::ErrorKind::InvalidData {
                    format!(
                        "；{}",
                        crate::crash::quarantine_broken(&crate::settings::path(&self.dirs))
                    )
                } else {
                    String::new()
                };
                self.logger.warn(
                    "settings",
                    &format!("改设置前读盘失败，沿用内存值：{e}{kept}"),
                );
                self.settings.clone()
            }
        };
        edit(&mut next);
        if let Err(e) = crate::settings::save(&self.dirs, &next) {
            self.logger.warn("settings", &format!("保存设置失败：{e}"));
        }
        self.settings = next;
        self.apply_world_settings();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_care_actions_and_reflects_checkmarks() {
        let mut settings = AppSettings::default();
        let default_items = build_context_menu(&settings);
        for hidden in ["摸摸头", "喂食", "喂水", "玩一会儿", "给零食"] {
            assert!(
                default_items.iter().all(|(text, _)| !text.contains(hidden)),
                "验证期不应展示照顾项 {hidden}"
            );
        }
        for moved in ["眼神配合动作", "窗顶地形"] {
            assert!(
                default_items.iter().all(|(text, _)| !text.contains(moved)),
                "{moved} 已移至调试窗口，不应出现在右键菜单"
            );
        }
        assert_eq!(default_items[0].0, "免打扰（固定空白区）");
        assert!(default_items[1].0.starts_with("散步频率："));

        settings.do_not_disturb = true;
        let flipped = build_context_menu(&settings);
        assert_eq!(flipped[0].0, "[x] 免打扰（固定空白区）");
    }

    #[test]
    fn cycles_wander_frequency_in_order() {
        assert_eq!(next_wander(WanderFrequency::Rare), WanderFrequency::Normal);
        assert_eq!(next_wander(WanderFrequency::Normal), WanderFrequency::Off);
        assert_eq!(next_wander(WanderFrequency::Off), WanderFrequency::Rare);
    }

    #[test]
    fn includes_quick_chat_before_debug_panel() {
        let items = build_context_menu(&AppSettings::default());
        let chat_idx = items
            .iter()
            .position(|(label, act)| label == "聊一句…" && *act == Some(ContextAction::QuickChat))
            .expect("右键菜单应包含快捷聊天入口");
        let debug_idx = items
            .iter()
            .position(|(label, _)| label == "调试面板…")
            .expect("右键菜单应包含调试面板入口");
        assert_eq!(chat_idx + 1, debug_idx);
    }
}
