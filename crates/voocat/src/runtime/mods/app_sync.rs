//! mod 接线在 `App` 侧的同步与快照刷新：工具/人设同步、重载、配色应用、报告日志与只读现状快照。

use serde_json::json;
use whisker_core::gaze::CoverPhase;
use whisker_mod::ModReport;
use whisker_render::cat::Look;

use super::{App, behavior_key, pomodoro_phase_key, presence_key, surface_key};

impl App {
    /// mod 装完、重载后，或者有 mod 中途被停用后，把工具与人设同步给大模型。没配大模型就只记下活跃数。
    pub(in crate::runtime) fn sync_mod_context(&mut self) {
        self.mods.synced_active = self.mods.host.active_count();
        let Some(brain) = self.brain.as_mut() else {
            return;
        };
        brain.set_mod_context(self.mods.tool_defs(), self.mods.persona_extras());
    }

    pub(super) fn sync_mods_if_disabled_changed(&mut self) {
        if self.mods.host.active_count() != self.mods.synced_active {
            self.sync_mod_context();
        }
    }

    /// 重载全部 mod，并同步日志报告、大模型工具/人设上下文与配色。
    pub(in crate::runtime) fn reload_mods(&mut self) -> Vec<ModReport> {
        let reports = self.mods.reload();
        self.note_mod_reports(&reports);
        self.sync_mod_context();
        self.apply_mod_look();
        reports
    }

    /// 按当前品种生成基础外观，并叠加 mod 交的配色与已选配饰。装完、重载或切换品种后调，下一帧就按新外观画。
    pub(in crate::runtime) fn apply_mod_look(&mut self) {
        let base = Look::from_breed(self.world.breed());
        self.look = match self.mods.look(base) {
            Ok(Some((mod_id, look))) => {
                self.logger.info("mod", &format!("配色用 mod {mod_id} 的"));
                look
            }
            Ok(None) => base,
            Err(note) => {
                self.logger.warn("mod", &note);
                base
            }
        };
        self.look.accessories = self.settings.accessory_set();
    }

    /// 装载报告逐条进日志（含序列帧形象包装载结果与非致命告警）。
    pub(in crate::runtime) fn note_mod_reports(&mut self, reports: &[ModReport]) {
        for report in reports {
            if report.ok {
                self.logger.info("mod", &format!("{} 装上了", report.id));
            } else {
                self.logger
                    .warn("mod", &format!("{} 没装上：{}", report.id, report.message));
            }
        }
        for warning in self.mods.take_sprite_warnings() {
            self.logger.warn("mod", &warning);
        }
        for warning in self.mods.take_missing_warnings() {
            self.logger.warn("mod", &warning);
        }
        if let Some(mod_id) = self.mods.sprite_pack_mod_id() {
            self.logger
                .info("mod", &format!("序列帧形象包用 mod {mod_id} 的"));
        }
    }

    /// 刷一份给 mod 看的只读现状快照（严禁透传原始窗口标题与可执行文件路径）。
    pub(in crate::runtime) fn refresh_mod_state(&mut self) {
        let p = self.world.perception();
        let n = self.world.needs();
        let a = self.world.affect();
        let breed = self.world.breed();
        let age = (self.world.age_months() * 10.0).round() / 10.0;
        let lively = (self.world.effective_lively() * 10.0).round() / 10.0;
        let pomo = self.world.pomodoro_status(self.clock.mono());
        let focus = p
            .focus
            .as_ref()
            .map(|f| json!({"app": f.app, "category": f.category.label()}));
        let local = self.local_now().0;
        let behavior = self.world.behavior();
        *self.mods.state.borrow_mut() = json!({
            "presence": presence_key(p.presence),
            "behavior": behavior.label(),
            "behavior_key": behavior_key(behavior),
            // 不叫 local：那是 Lua 的关键字，mod 里写不出 state.local。
            "local_time": format!("{:02}:{:02}", local / 3600, local % 3600 / 60),
            "day_phase": self.world.day_phase().as_str(),
            "needs": {
                "hunger": n.hunger,
                "thirst": n.thirst,
                "fatigue": n.fatigue,
                "weight": n.weight,
                "happiness": n.happiness,
            },
            "affect": {
                "joy": (a.joy * 1000.0).round() / 1000.0,
                "fear": (a.fear * 1000.0).round() / 1000.0,
                "anger": (a.anger * 1000.0).round() / 1000.0,
            },
            "profile": {
                "breed": breed.as_str(),
                "age_months": age,
                "effective_lively": lively,
            },
            "surface": surface_key(self.world.support()),
            "do_not_disturb": self.settings.do_not_disturb,
            "pomodoro": {
                "phase": pomodoro_phase_key(pomo.phase),
                "paused": pomo.paused,
                "quiet_focus": pomo.quiet_focus,
            },
            "mood": self.world.mood(),
            "focus": focus,
            "work_minutes": self.world.work_ms() / 60_000,
        });
    }

    pub(super) fn is_mod_privacy_masked(&self) -> bool {
        self.world.perception().password_focus || self.world.cover_phase() != CoverPhase::Off
    }

    pub(super) fn is_mod_lifecycle_blocked(&self) -> bool {
        self.world.is_onboarding() || self.world.is_departing()
    }

    pub(super) fn note_mod_failures(&mut self) {
        for error in self.mods.host.take_failures() {
            self.logger.warn("mod", &error.to_string());
        }
    }

    pub(in crate::runtime) fn tool_exists(&self, name: &str) -> bool {
        crate::runtime::driver::BUILTIN_TOOLS.contains(&name) || self.mods.host.owns_tool(name)
    }
}
