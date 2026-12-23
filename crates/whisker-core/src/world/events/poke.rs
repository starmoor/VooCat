//! `World::handle` 的轻戳摸头与连续狂点烦躁事件处理器。

use crate::{affect::AffectChannel, behavior::MicroId};

use super::super::*;

/// 轻戳摸头的呼噜音效增益，与 `Event::Action(Action::Pet)` 对齐。
const PET_POKE_GAIN: f32 = 0.70;
/// 连续狂点触发的烦躁情绪脉冲幅度。
const ANNOYED_ANGER_IMPULSE: f32 = 0.35;
/// 连续狂点触发的克制短音增益。
const ANNOYED_POKE_GAIN: f32 = 0.55;

impl World {
    pub(super) fn handle_poke(&mut self, annoyed: bool, now: MonoMs) -> Vec<Effect> {
        self.bump_mono(now);
        if self.onboard.is_some()
            || self.depart.is_some()
            || self.cover.is_active()
            || self.perception.password_focus
            || self.behavior.is_physical()
        {
            return vec![];
        }
        if self.peek_box_active() {
            return self.trigger_peek_box_pop(now);
        }
        let mut effects = Vec::new();
        if !annoyed {
            if let Some(pos) = self.cursor
                && self.on_body
            {
                let zone = classify_pet_zone(pos, self.rect(), self.behavior.facing_left);
                if !self.zone_is_comfort(zone) {
                    return self.try_trigger_sensitive_protest(zone, now);
                }
            }
            self.stats.apply(Action::Pet);
            if self.stats.needs().fatigue < 75.0 {
                self.apply_care_reaction(Action::Pet, now);
            }
            self.behavior.note_action(Action::Pet, now);
            if let Some(snd) = self.try_emit_sound(SoundCue::Purr, PET_POKE_GAIN, now) {
                effects.push(snd);
            }
            return effects;
        }
        self.affect
            .apply_impulse(AffectChannel::Anger, ANNOYED_ANGER_IMPULSE);
        if self.behavior.current != Behavior::Sleep {
            if self.behavior.force_micro(MicroId::EarFlatten, None).is_ok() {
                self.current_rig = None;
            }
            if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, ANNOYED_POKE_GAIN, now) {
                effects.push(snd);
            }
        }
        effects
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk() -> World {
        let work = Rect::new(0, 0, 1920, 1040);
        World::new(Point::new(0, 0), Point::new(192, 288), work, 7)
    }

    fn poke(w: &mut World, annoyed: bool, ms: u64) -> Vec<Effect> {
        let ev = Event::Poke {
            annoyed,
            now: MonoMs(ms),
        };
        w.handle(ev)
    }

    fn has_cue(fx: &[Effect], want: SoundCue) -> bool {
        fx.iter()
            .any(|e| matches!(e, Effect::PlaySound { cue, .. } if *cue == want))
    }

    #[test]
    fn poke_gentle_annoyed_and_sleep() {
        let mut w = mk();
        let h0 = w.needs().happiness;
        let fx = poke(&mut w, false, 1_000);
        assert!(w.needs().happiness > h0 && w.affect().anger == 0.0);
        assert!(has_cue(&fx, SoundCue::Purr));

        w.behavior.current = Behavior::Idle;
        let h1 = w.needs().happiness;
        let fx = poke(&mut w, true, 2_000);
        assert!((w.affect().anger - ANNOYED_ANGER_IMPULSE).abs() < 1e-5);
        assert_eq!(w.needs().happiness, h1);
        assert_eq!(w.active_micro_ids().0, Some(MicroId::EarFlatten));
        assert!(has_cue(&fx, SoundCue::Chirp));

        let mut s = mk();
        s.behavior.current = Behavior::Sleep;
        let fx = poke(&mut s, true, 2_000);
        assert!(s.affect().anger > 0.0 && s.behavior() == Behavior::Sleep);
        assert_eq!(s.active_micro_ids(), (None, None));
        assert!(fx.is_empty());
    }

    #[test]
    fn poke_respects_onboard_cover_and_physical_gates() {
        let now = MonoMs(3_000);
        let mut ob = mk();
        let act = crate::onboard::OnboardAct::Package;
        ob.handle(Event::OnboardStart {
            act,
            replay: false,
            name: String::new(),
            now,
        });
        assert!(poke(&mut ob, false, 3_000).is_empty());

        let mut cv = mk();
        cv.handle(Event::PasswordFocus { focused: true, now });
        assert!(poke(&mut cv, true, 3_000).is_empty() && cv.affect().anger == 0.0);

        let mut hd = mk();
        hd.handle(Event::DragStart {
            pos: Point::new(10, 10),
        });
        assert!(poke(&mut hd, true, 3_000).is_empty() && hd.affect().anger == 0.0);
    }
}
