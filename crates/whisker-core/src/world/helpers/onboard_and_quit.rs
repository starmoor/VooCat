//! 开箱步骤应用、声音门控、焦点时段导出与退出关门演出编排。

use super::super::*;

impl World {
    pub(in crate::world) fn apply_onboard_act_affect(&mut self, act: OnboardAct) {
        use crate::affect::AffectChannel;
        match act {
            OnboardAct::Flee => self.affect.apply_impulse(AffectChannel::Fear, 0.75),
            OnboardAct::Calm => {
                self.affect.apply_impulse(AffectChannel::Fear, -0.45);
                self.affect.apply_impulse(AffectChannel::Joy, 0.15);
            }
            _ => {}
        }
    }

    /// 经由 `SoundGate` 校验静默门控与冷却节流后产出 `Effect::PlaySound`。
    pub(in crate::world) fn try_emit_sound(
        &mut self,
        cue: SoundCue,
        gain: f32,
        now: MonoMs,
    ) -> Option<Effect> {
        let ctx = SoundGateContext {
            quiet: self.perception.is_quiet(),
            do_not_disturb: self.do_not_disturb || self.pomodoro.is_quiet_focus(),
            password_focus: self.perception.password_focus || self.cover.is_active(),
            onboarding: self.onboard.is_some(),
        };
        self.sound_gate.try_emit(cue, gain, now, ctx)
    }

    pub(in crate::world) fn apply_onboard_step(
        &mut self,
        step: OnboardStep,
        now: MonoMs,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        if let Some(meta) = step.note_meta {
            self.breed = meta.breed;
            self.age_months = crate::stats::sanitize_age(meta.age_months);
        }
        if let Some(act) = step.entered_act {
            self.apply_onboard_act_affect(act);
        }
        if let Some(pos) = step.move_to {
            let pos = self.clamped(pos);
            if pos != self.pos {
                self.pos = pos;
                effects.push(Effect::MoveWindow { pos });
            }
        }
        if let Some((cue, gain)) = step.sound
            && let Some(fx) = self.try_emit_sound(cue, gain, now)
        {
            effects.push(fx);
        }
        if let Some(name) = step.save_name {
            effects.push(Effect::OnboardSaveName { name });
        }
        if step.save_llm {
            effects.push(Effect::OnboardSaveLlm);
        }
        if let Some(flags) = step.progress {
            effects.push(Effect::OnboardProgress(flags));
        }
        if step.finished
            && let Some(ob) = self.onboard.take()
        {
            if !ob.is_replay() {
                self.behavior.nest = self.clamped(ob.nest());
            }
            self.last_tick_at = None;
            self.behavior.reset_clock();
            self.stage_prop.clear();
            self.rig_blender.reset();
            self.current_rig = None;
            self.calibrate_support_after_restore();
            self.maybe_auto_pawprints(now, true);
        }
        effects
    }

    /// 定稿的焦点时段变成持久化效果。写不写盘由运行时决定。
    pub(in crate::world) fn usage_effects(&mut self) -> Vec<Effect> {
        self.perception
            .take_closed_spans()
            .into_iter()
            .map(Effect::RecordUsage)
            .collect()
    }

    pub(in crate::world) fn request_quit(&mut self, reason: &str, now: MonoMs) -> Vec<Effect> {
        if self.quit {
            return vec![];
        }
        // 二次点击退出或开箱流程中不播放关门演出，立刻退出避免拖延或卡住用户。
        if self.depart.is_some() || self.onboard.is_some() {
            self.depart = None;
            return self.quit(reason);
        }
        let was_held = self.behavior.is_held();
        self.behavior.cancel_occlusion_in_place(now);
        self.behavior.cancel_physical(now);
        self.clear_support();
        self.landing_fx_ms = None;
        self.last_tick_at = Some(now);
        self.last_tick = now;
        let facing_left = self.anim.facing_left();
        let theme = crate::depart::DepartTheme::pick(self.behavior.local_hour(), self.seed ^ now.0);
        let depart = DepartState::with_theme(now, reason.to_string(), facing_left, theme);
        self.stage_prop.set_direct(depart.stage_prop());
        self.depart = Some(depart);
        self.rig_blender.reset();
        self.current_rig = None;
        let mut effects = Vec::new();
        self.flush_peek_restore(&mut effects);
        if was_held {
            effects.push(Effect::CaptureMouse { on: false });
        }
        effects.push(Effect::Present);
        effects
    }

    pub(in crate::world) fn quit(&mut self, reason: &str) -> Vec<Effect> {
        self.depart = None;
        self.quit = true;
        // 还在进行的那一段也落定，否则最后一次切换窗口之后的时间整段丢失。
        let mut effects = Vec::new();
        if let Some(now) = self.last_now {
            self.perception.interrupt(now);
            effects.extend(self.usage_effects());
        }
        effects.extend([
            Effect::Log {
                level: LogLevel::Info,
                target: "world".into(),
                message: format!("quit: {reason}"),
            },
            Effect::Quit { code: 0 },
        ]);
        effects
    }
}
