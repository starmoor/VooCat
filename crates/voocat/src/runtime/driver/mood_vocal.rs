//! 多情绪拟猫声谱运行时控制器（Batch 77 · ID-89）：严守静音、免打扰、全屏、密码框、隐私遮挡与离场门控，并维护单类独立冷却与全局最小间隔防连发。

#[cfg(test)]
use whisker_core::gaze::CoverPhase;
#[cfg(test)]
use whisker_platform::sound::{MoodVocalKind, synth_mood_vocal_wav};

#[cfg(test)]
use super::App;

/// 任意两次拟猫声谱之间的全局最小间隔（毫秒）。
#[cfg(test)]
pub(in crate::runtime) const MOOD_VOCAL_GLOBAL_MIN_GAP_MS: u64 = 4_000;
/// 打招呼颤音独立冷却（毫秒）。
#[cfg(test)]
pub(in crate::runtime) const COOLDOWN_GREETING_TRILL_MS: u64 = 60_000;
/// 撒娇咕噜独立冷却（毫秒）。
#[cfg(test)]
pub(in crate::runtime) const COOLDOWN_AFFECTION_PURR_MS: u64 = 20_000;
/// 委屈短哼独立冷却（毫秒）。
#[cfg(test)]
pub(in crate::runtime) const COOLDOWN_SOFT_WHIMPER_MS: u64 = 30_000;
/// 逗猫咔哒双连音独立冷却（毫秒）。
#[cfg(test)]
pub(in crate::runtime) const COOLDOWN_PLAYFUL_CHIRP_MS: u64 = 12_000;

/// 拟猫声谱播放前的静默与隐私门控输入快照。
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::runtime) struct MoodVocalGateInput {
    pub muted: bool,
    pub do_not_disturb: bool,
    pub fullscreen: bool,
    pub password_focus: bool,
    pub privacy_cover: bool,
    pub departing: bool,
    pub volume: f32,
}

#[cfg(test)]
impl MoodVocalGateInput {
    /// 任一静默/隐私/离场门控命中或音量非法/静音时返回 `true`。
    pub(in crate::runtime) fn is_blocked(&self) -> bool {
        self.muted
            || self.do_not_disturb
            || self.fullscreen
            || self.password_focus
            || self.privacy_cover
            || self.departing
            || !self.volume.is_finite()
            || self.volume <= 0.0
    }
}

/// 维护 4 类拟猫声谱独立冷却与全局防连发的运行时控制器。
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub(in crate::runtime) struct MoodVocalController {
    last_any_ms: Option<u64>,
    last_per_kind: [Option<u64>; 4],
}

#[cfg(test)]
impl MoodVocalController {
    /// 创建尚未触发过任何声谱的新控制器。
    pub(in crate::runtime) const fn new() -> Self {
        Self {
            last_any_ms: None,
            last_per_kind: [None; 4],
        }
    }

    const fn kind_index(kind: MoodVocalKind) -> usize {
        match kind {
            MoodVocalKind::GreetingTrill => 0,
            MoodVocalKind::AffectionPurr => 1,
            MoodVocalKind::SoftWhimper => 2,
            MoodVocalKind::PlayfulChirp => 3,
        }
    }

    const fn cooldown_ms(kind: MoodVocalKind) -> u64 {
        match kind {
            MoodVocalKind::GreetingTrill => COOLDOWN_GREETING_TRILL_MS,
            MoodVocalKind::AffectionPurr => COOLDOWN_AFFECTION_PURR_MS,
            MoodVocalKind::SoftWhimper => COOLDOWN_SOFT_WHIMPER_MS,
            MoodVocalKind::PlayfulChirp => COOLDOWN_PLAYFUL_CHIRP_MS,
        }
    }

    /// 门控与冷却均通过时合成并返回合法 WAV 字节流；任一门控拦截时不消耗冷却。
    pub(in crate::runtime) fn try_synth(
        &mut self,
        kind: MoodVocalKind,
        now_ms: u64,
        gate: MoodVocalGateInput,
    ) -> Option<Vec<u8>> {
        if gate.is_blocked() {
            return None;
        }
        if self
            .last_any_ms
            .is_some_and(|prev| now_ms.saturating_sub(prev) < MOOD_VOCAL_GLOBAL_MIN_GAP_MS)
        {
            return None;
        }
        let idx = Self::kind_index(kind);
        if self.last_per_kind[idx]
            .is_some_and(|prev| now_ms.saturating_sub(prev) < Self::cooldown_ms(kind))
        {
            return None;
        }
        let wav = synth_mood_vocal_wav(kind, gate.volume.clamp(0.0, 1.0));
        self.last_any_ms = Some(now_ms);
        self.last_per_kind[idx] = Some(now_ms);
        Some(wav)
    }
}

#[cfg(test)]
impl App {
    /// 从当前运行时设置与内核状态组装拟猫声谱门控快照（只读，不改动既有播放路径）。
    pub(in crate::runtime) fn mood_vocal_gate(&self) -> MoodVocalGateInput {
        let volume_pct = self.settings.effective_volume();
        MoodVocalGateInput {
            muted: volume_pct == 0,
            do_not_disturb: self.settings.do_not_disturb || self.world.do_not_disturb(),
            fullscreen: self.world.perception().has_fullscreen(),
            password_focus: self.world.perception().password_focus,
            privacy_cover: self.world.cover_phase() != CoverPhase::Off,
            departing: self.world.is_departing(),
            volume: f32::from(volume_pct.min(100)) / 100.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use whisker_core::geom::Point;

    use crate::runtime::tests;

    use super::*;

    fn open_gate() -> MoodVocalGateInput {
        MoodVocalGateInput {
            muted: false,
            do_not_disturb: false,
            fullscreen: false,
            password_focus: false,
            privacy_cover: false,
            departing: false,
            volume: 0.72,
        }
    }

    #[test]
    fn mood_vocal_all_four_kinds_emit_valid_wav() {
        let mut ctrl = MoodVocalController::new();
        let mut now = 0u64;
        for kind in MoodVocalKind::ALL {
            let wav = ctrl
                .try_synth(kind, now, open_gate())
                .expect("开放门控下应正常合成 WAV");
            assert!(wav.len() > 44);
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            now += MOOD_VOCAL_GLOBAL_MIN_GAP_MS;
        }
    }

    #[test]
    fn mood_vocal_enforces_global_gap_and_per_kind_cooldown() {
        let mut ctrl = MoodVocalController::new();
        let g = open_gate();
        assert!(
            ctrl.try_synth(MoodVocalKind::PlayfulChirp, 10_000, g)
                .is_some()
        );
        // 全局最小间隔内，即使不同种类也必须拦截。
        assert!(
            ctrl.try_synth(MoodVocalKind::AffectionPurr, 12_000, g)
                .is_none()
        );
        // 超过全局间隔后，不同种类可正常输出。
        assert!(
            ctrl.try_synth(MoodVocalKind::AffectionPurr, 14_000, g)
                .is_some()
        );
        // 同类 PlayfulChirp 在 12s 冷却内必须拦截（18_000 - 10_000 = 8_000 < 12_000）。
        assert!(
            ctrl.try_synth(MoodVocalKind::PlayfulChirp, 18_000, g)
                .is_none()
        );
        // 冷却结束后可再次输出（22_000 - 10_000 = 12_000）。
        assert!(
            ctrl.try_synth(MoodVocalKind::PlayfulChirp, 22_000, g)
                .is_some()
        );
    }

    #[test]
    fn mood_vocal_gates_block_without_consuming_cooldown() {
        let mut ctrl = MoodVocalController::new();
        let blocked_cases = [
            MoodVocalGateInput {
                muted: true,
                ..open_gate()
            },
            MoodVocalGateInput {
                do_not_disturb: true,
                ..open_gate()
            },
            MoodVocalGateInput {
                fullscreen: true,
                ..open_gate()
            },
            MoodVocalGateInput {
                password_focus: true,
                ..open_gate()
            },
            MoodVocalGateInput {
                privacy_cover: true,
                ..open_gate()
            },
            MoodVocalGateInput {
                departing: true,
                ..open_gate()
            },
            MoodVocalGateInput {
                volume: 0.0,
                ..open_gate()
            },
            MoodVocalGateInput {
                volume: f32::NAN,
                ..open_gate()
            },
        ];
        for (i, gate) in blocked_cases.into_iter().enumerate() {
            assert!(
                ctrl.try_synth(MoodVocalKind::GreetingTrill, i as u64 * 100, gate)
                    .is_none(),
                "门控用例 {i} 应拦截播放"
            );
        }
        // 全部被门控拦截后不应消耗冷却，恢复开放门控后可立即合成。
        assert!(
            ctrl.try_synth(MoodVocalKind::GreetingTrill, 1_000, open_gate())
                .is_some()
        );
    }

    #[test]
    fn mood_vocal_gate_reads_app_settings_and_dnd() {
        let (mut app, _rx) = tests::app(tests::monitors(), Point::new(0, 0), None);
        app.settings.volume = 65;
        app.settings.muted = false;
        app.settings.do_not_disturb = false;
        let open = app.mood_vocal_gate();
        assert!(!open.is_blocked());
        assert!((open.volume - 0.65).abs() < 1e-5);

        app.settings.muted = true;
        assert!(app.mood_vocal_gate().is_blocked());

        app.settings.muted = false;
        app.settings.do_not_disturb = true;
        assert!(app.mood_vocal_gate().is_blocked());
    }
}
