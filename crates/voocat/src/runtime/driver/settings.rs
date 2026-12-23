//! 运行时应用设置同步与设置/大模型配置热重载驱动方法。

use super::*;

impl App {
    /// 将当前 `self.settings` 同步到内核；关闭窗顶地形或开启免打扰时若猫站在窗顶则立刻执行下落效果。
    pub(in crate::runtime) fn apply_world_settings(&mut self) {
        self.world.note_mono(self.clock.mono());
        let was_terrain = self.world.window_terrain();
        let was_dnd = self.world.do_not_disturb();
        self.world.set_wander(self.settings.wander);
        self.world.set_gaze_mode(self.settings.gaze_mode);
        let enable_terrain = (!was_terrain && self.settings.window_terrain)
            || (was_dnd && !self.settings.do_not_disturb && self.settings.window_terrain);
        if enable_terrain {
            self.focus_dirty = true;
        }
        if !self.settings.window_terrain || self.settings.do_not_disturb {
            self.reset_fast_poll();
        }
        for effect in self.world.set_window_terrain(self.settings.window_terrain) {
            if let Err(e) = self.execute(effect) {
                self.logger
                    .warn("settings", &format!("应用窗顶地形设置效果失败：{e}"));
            }
        }
        for effect in self.world.set_do_not_disturb(self.settings.do_not_disturb) {
            if let Err(e) = self.execute(effect) {
                self.logger
                    .warn("settings", &format!("应用免打扰设置效果失败：{e}"));
            }
        }
        self.platform.apply_ui_theme(&self.settings.ui_theme);
        self.sync_brain_chat_tone();
    }

    /// 将当前 `settings.toml` 中的对话性格倾向（粘人 / 傲娇 / 话痨）同步到大模型上下文。
    pub(in crate::runtime) fn sync_brain_chat_tone(&mut self) {
        if let Some(brain) = self.brain.as_mut() {
            brain.set_chat_tone(crate::runtime::context::ChatTone::from_settings(
                &self.settings,
            ));
        }
    }

    /// 重新读 `settings.toml`。
    pub(in crate::runtime) fn reload_settings(&mut self) -> io::Result<()> {
        self.settings = crate::settings::load(&self.dirs)?;
        self.apply_world_settings();
        self.logger.info(
            "settings",
            &format!(
                "载入设置：音量 {}% 静音 {} 散步 {} 窗顶地形 {} 免打扰 {} 眼神 {} 阴影 {} 番茄钟 {}/{} 分",
                self.settings.volume,
                self.settings.muted,
                self.settings.wander.as_str(),
                self.settings.window_terrain,
                self.settings.do_not_disturb,
                self.settings.gaze_mode.as_str(),
                self.settings.shadow_style.as_str(),
                self.settings.pomodoro_focus_mins,
                self.settings.pomodoro_break_mins
            ),
        );
        Ok(())
    }

    /// 重新读 `llm.toml` 并按最新配置切换或关闭大模型工作线程，保留现有记忆。
    pub(in crate::runtime) fn reload_llm(&mut self) {
        let memory = match self.brain.take() {
            Some(brain) => brain.memory,
            None => std::mem::take(&mut self.memory_without_brain),
        };
        match crate::llm_config::choose(&self.dirs) {
            Ok(crate::llm_config::Choice::Ready(llm)) => {
                let described = llm.describe();
                let started =
                    super::super::spawn_brain(llm.provider, memory.clone(), self.persona.clone());
                match started {
                    Ok(brain) => {
                        self.logger
                            .info("settings", &format!("大模型已热重载：{described}"));
                        self.brain = Some(brain);
                        self.sync_mod_context();
                        self.sync_brain_chat_tone();
                        self.refresh_reminders_summary();
                    }
                    Err(e) => {
                        self.logger
                            .warn("settings", &format!("热重载大模型失败，退回规则版：{e}"));
                        self.memory_without_brain = memory;
                    }
                }
            }
            Ok(crate::llm_config::Choice::Disabled | crate::llm_config::Choice::Missing) => {
                self.logger.info("settings", "大模型已关闭，切回规则版");
                self.memory_without_brain = memory;
            }
            Err(e) => {
                self.logger
                    .warn("settings", &format!("重读大模型配置失败，退回规则版：{e}"));
                self.memory_without_brain = memory;
            }
        }
    }
}
