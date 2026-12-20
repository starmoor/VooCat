//! 宠物右键菜单与调试面板共用的移动、跳跃、气泡门控、窗口刷新与设置落盘辅助方法。

use std::io;

use whisker_core::{behavior::Behavior, event::Event, terrain::SurfaceId, time::MonoMs};

use crate::settings::AppSettings;

use super::App;

impl App {
    /// 向指定水平方向走一段（负左正右），供右键菜单与调试面板复用。
    pub(in crate::runtime) fn trigger_walk(
        &mut self,
        dir: i8,
        now: MonoMs,
    ) -> Result<String, String> {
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
    pub(in crate::runtime) fn trigger_jump_window(
        &mut self,
        now: MonoMs,
    ) -> Result<String, String> {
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
    pub(in crate::runtime) fn trigger_jump_highest(
        &mut self,
        now: MonoMs,
    ) -> Result<String, String> {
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
    pub(in crate::runtime) fn trigger_jump_direction(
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
    pub(in crate::runtime) fn trigger_jump_floor(&mut self, now: MonoMs) -> Result<String, String> {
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

    pub(in crate::runtime) fn say_if_unmasked(&mut self, msg: String, now: MonoMs, ms: u64) {
        if self.world.is_onboarding()
            || self.world.is_departing()
            || self.world.perception().password_focus
            || self.world.cover_phase() != whisker_core::gaze::CoverPhase::Off
        {
            return;
        }
        self.world.say(msg, now, ms);
    }

    pub(in crate::runtime) fn say_menu_note(&mut self, msg: String, now: MonoMs, ms: u64) {
        self.logger.info("menu", &msg);
        self.say_if_unmasked(msg, now, ms);
    }

    /// 非注入状态下立刻刷新一次真实窗口快照，返回是否成功（注入模式下直接返回 `true`）。
    pub(in crate::runtime) fn refresh_windows_for_menu(&mut self, now: MonoMs) -> bool {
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
    pub(in crate::runtime) fn mutate_setting(&mut self, edit: impl FnOnce(&mut AppSettings)) {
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
