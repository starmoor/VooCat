//! 首次开箱的外部输入分发：便签随机与编辑、铭牌刻字与确认、大模型探活呼叫结果、跳过与跳幕。

use super::{OnboardAct, OnboardInput, OnboardNoteMeta, OnboardState, OnboardStep};
use crate::{
    geom::{Point, Rect},
    sound::SoundCue,
    stats::{Breed, age_from_seed, sanitize_age},
};

impl OnboardState {
    /// 处理外部输入（铭牌敲字、呼叫、跳过、跳转）。
    pub fn handle_input(
        &mut self,
        input: OnboardInput,
        cursor: Option<Point>,
        area: Rect,
        size: Point,
    ) -> OnboardStep {
        let mut step = OnboardStep::default();
        match input {
            OnboardInput::ShuffleNote { seed } => {
                if self.act == OnboardAct::Package && self.package.can_edit_note() {
                    let (breed, age_months) = self.pick_shuffled_note(seed);
                    self.apply_note_meta(breed, age_months, &mut step);
                }
            }
            OnboardInput::SetNoteMeta { breed, age_months } => {
                if self.act == OnboardAct::Package && self.package.can_edit_note() {
                    self.apply_note_meta(breed, age_months, &mut step);
                }
            }
            OnboardInput::ConfirmNote => {
                if self.act == OnboardAct::Package && self.package.on_click() {
                    self.idle_ms = 0;
                    step.sound = Some((SoundCue::BoxRustle, 0.85));
                }
            }
            OnboardInput::JumpAct(target) => {
                self.enter_act(target, cursor, area, size, Some(&mut step));
                step.move_to = Some(self.cur_pos);
            }
            OnboardInput::FocusNameplate => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    self.nameplate.focus();
                    self.idle_ms = 0;
                    if self.speech.as_deref() == Some("点铭牌开始刻") {
                        self.speech = None;
                    }
                }
            }
            OnboardInput::NameComposeTick => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    self.idle_ms = 0;
                    step.sound = Some(self.nameplate.compose_tick());
                }
            }
            OnboardInput::SetNameText { text, error_line } => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    self.idle_ms = 0;
                    step.sound = self.nameplate.set_text(text, error_line.is_some());
                    if let Some(line) = error_line {
                        self.speech = Some(line);
                    } else if self.speech.as_deref() == Some("点铭牌开始刻")
                        || self.speech.as_deref() == Some("铭牌刻不下了")
                        || self.speech.as_deref() == Some("这个字刻不出来")
                    {
                        self.speech = None;
                    }
                }
            }
            OnboardInput::ConfirmName { name } => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    let clean = name.trim();
                    if !clean.is_empty() {
                        self.name = clean.to_string();
                        self.nameplate.confirm(clean);
                        self.named = true;
                        self.speech = Some(format!("{}……是我吗？", self.name));
                        self.outro_ms = Some(0);
                        step.sound = Some((SoundCue::Chime, 0.80));
                        if !self.replay {
                            step.save_name = Some(self.name.clone());
                            step.progress = Some(self.progress_flags(false));
                        }
                    }
                }
            }
            OnboardInput::SkipName => {
                if self.act == OnboardAct::Nameplate && self.outro_ms.is_none() {
                    self.finish_name_skip(&mut step);
                }
            }
            OnboardInput::CallStart => {
                if self.act == OnboardAct::Call && !self.call_busy && self.outro_ms.is_none() {
                    self.call_busy = true;
                    self.call_ask_keep = false;
                    self.idle_ms = 0;
                    self.speech = Some("呼叫喵星中……".to_string());
                }
            }
            OnboardInput::CallValidationError { line } => {
                if self.act == OnboardAct::Call && !self.call_busy && self.outro_ms.is_none() {
                    self.call_ask_keep = false;
                    self.idle_ms = 0;
                    self.speech = Some(line);
                }
            }
            OnboardInput::CallPingResult {
                passed,
                ask_keep,
                line,
            } => {
                if self.act == OnboardAct::Call && self.call_busy && self.outro_ms.is_none() {
                    self.call_busy = false;
                    self.idle_ms = 0;
                    self.speech = Some(line);
                    if passed {
                        self.signal = 1.0;
                        self.has_llm = true;
                        self.called = true;
                        self.call_ask_keep = false;
                        self.outro_ms = Some(0);
                        step.sound = Some((SoundCue::Chime, 0.85));
                        if !self.replay {
                            step.save_llm = true;
                            step.progress = Some(self.progress_flags(false));
                        }
                    } else {
                        self.signal = 0.0;
                        self.call_ask_keep = ask_keep;
                    }
                }
            }
            OnboardInput::CallKeep => {
                if self.act == OnboardAct::Call && self.call_ask_keep && self.outro_ms.is_none() {
                    self.call_ask_keep = false;
                    self.has_llm = true;
                    self.called = true;
                    self.speech = Some("等充上话费再叫你".to_string());
                    self.outro_ms = Some(0);
                    if !self.replay {
                        step.save_llm = true;
                        step.progress = Some(self.progress_flags(false));
                    }
                }
            }
            OnboardInput::CallSkip => {
                if self.act == OnboardAct::Call && self.outro_ms.is_none() {
                    self.finish_call_skip(&mut step);
                }
            }
        }
        step
    }

    fn pick_shuffled_note(&self, seed: u64) -> (Breed, f32) {
        // 优先直接按种子确定性映射；若恰好与当前便签相同，顺延最多 8 步避免「换一张」无变化。
        for offset in 0..8u64 {
            let s = seed.wrapping_add(offset);
            let breed = Breed::from_seed(s);
            let age = age_from_seed(s);
            if self.shipping_note.is_empty()
                || super::format_shipping_note(breed, age) != self.shipping_note
            {
                return (breed, age);
            }
        }
        let fallback = seed.wrapping_add(8);
        (Breed::from_seed(fallback), age_from_seed(fallback))
    }

    fn apply_note_meta(&mut self, breed: Breed, age_months: f32, step: &mut OnboardStep) {
        let age_months = sanitize_age(age_months);
        self.shipping_note = super::format_shipping_note(breed, age_months);
        self.package.trigger_note_wiggle();
        step.sound = Some((SoundCue::BoxRustle, 0.55));
        if !self.replay {
            step.note_meta = Some(OnboardNoteMeta { breed, age_months });
        }
    }

    pub(super) fn finish_name_skip(&mut self, step: &mut OnboardStep) {
        self.name = "团子".to_string();
        self.named = true;
        self.speech = Some("那……先叫我团子吧。".to_string());
        self.outro_ms = Some(0);
        if !self.replay {
            step.progress = Some(self.progress_flags(false));
        }
    }

    pub(super) fn finish_call_skip(&mut self, step: &mut OnboardStep) {
        self.call_busy = false;
        self.call_ask_keep = false;
        self.called = true;
        self.speech = Some("那……以后再打吧。".to_string());
        self.outro_ms = Some(0);
        if !self.replay {
            step.progress = Some(self.progress_flags(false));
        }
    }
}
