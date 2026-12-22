//! 运行时伴随环境音循环驱动（ID-58 / ID-66 / ID-83）：按 `App::active_ambient_sound()` 与昼夜/月光柔和音量增量同步播放器状态，支持番茄钟自动联动与音量变更重合成，静默态与退出时立刻静音。

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

use whisker_platform::sound::{
    AmbientPlayer, AmbientSoundKind, SAMPLE_RATE, SystemAmbientPlayer,
    ambient::apply_circadian_volume, synthesize_ambient_loop_with_volume,
};

use super::App;

/// 单段可无缝循环的环境音合成时长（毫秒），兼顾首播响应速度与听感自然度。
pub(super) const AMBIENT_LOOP_DURATION_MS: u32 = 2_400;

/// 增量式伴随环境音控制器：仅在目标声景或音量变化时驱动底层播放器，并按 `(声景, 音量)` 缓存 WAV 字节流避免重复合成。
pub(in crate::runtime) struct AmbientAudioController<P: AmbientPlayer> {
    player: P,
    playing: AmbientSoundKind,
    playing_volume: u8,
    wav_cache: HashMap<(AmbientSoundKind, u8), Vec<u8>>,
}

impl<P: AmbientPlayer> AmbientAudioController<P> {
    pub(in crate::runtime) fn new(player: P) -> Self {
        Self {
            player,
            playing: AmbientSoundKind::Off,
            playing_volume: 0,
            wav_cache: HashMap::new(),
        }
    }

    /// 增量同步到目标声景与音量百分比（`0..=100`）；若均未变化则返回 `false` 且不触发任何播放器调用。
    pub(in crate::runtime) fn sync(&mut self, target: AmbientSoundKind, volume_pct: u8) -> bool {
        let clamped_vol = volume_pct.min(100);
        let (next_kind, next_vol) = if target == AmbientSoundKind::Off || clamped_vol == 0 {
            (AmbientSoundKind::Off, 0)
        } else {
            (target, clamped_vol)
        };
        if self.playing == next_kind && self.playing_volume == next_vol {
            return false;
        }
        if next_kind == AmbientSoundKind::Off {
            self.player.stop();
            self.playing = AmbientSoundKind::Off;
            self.playing_volume = 0;
            return true;
        }
        let wav = self
            .wav_cache
            .entry((next_kind, next_vol))
            .or_insert_with(|| {
                synthesize_ambient_loop_with_volume(
                    next_kind,
                    SAMPLE_RATE,
                    AMBIENT_LOOP_DURATION_MS,
                    next_vol,
                )
                .to_wav_bytes()
            })
            .clone();
        self.player.play_loop(next_kind, wav);
        self.playing = next_kind;
        self.playing_volume = next_vol;
        true
    }

    /// 按本地小时与月光护眼开关自动应用昼夜柔和音量缩放后增量同步；同有效档位自动去重不重合成。
    #[cfg(test)]
    pub(super) fn sync_circadian(
        &mut self,
        target: AmbientSoundKind,
        base_volume_pct: u8,
        local_hour: u8,
        moonlight_tint: bool,
    ) -> bool {
        let effective = apply_circadian_volume(base_volume_pct, local_hour, moonlight_tint);
        self.sync(target, effective)
    }

    /// 立刻停止播放并复位状态。
    pub(super) fn stop(&mut self) {
        self.sync(AmbientSoundKind::Off, 0);
    }

    #[cfg(test)]
    pub(super) fn playing(&self) -> AmbientSoundKind {
        self.playing
    }

    #[cfg(test)]
    pub(super) fn playing_volume(&self) -> u8 {
        self.playing_volume
    }

    #[cfg(test)]
    pub(in crate::runtime) fn player(&self) -> &P {
        &self.player
    }
}

static AMBIENT_CONTROLLER: OnceLock<Mutex<AmbientAudioController<SystemAmbientPlayer>>> =
    OnceLock::new();
static OFF_WORK_GUARD: OnceLock<Mutex<crate::settings::OffWorkGuard>> = OnceLock::new();

fn global_controller() -> &'static Mutex<AmbientAudioController<SystemAmbientPlayer>> {
    AMBIENT_CONTROLLER
        .get_or_init(|| Mutex::new(AmbientAudioController::new(SystemAmbientPlayer::new())))
}

impl App {
    /// 计算当前伴随环境音实际生效音量百分比（叠加全局音量、`ambient_volume`、昼夜柔和系数与月光护眼衰减，静默态返回 0）。
    pub(in crate::runtime) fn effective_ambient_volume(&self) -> u8 {
        let master = self.settings.effective_volume();
        if master == 0 || self.active_ambient_sound() == AmbientSoundKind::Off {
            return 0;
        }
        let amb = crate::settings::clamp_ambient_volume(self.settings.ambient_volume);
        let base = ((u16::from(master) * u16::from(amb)) / 100).clamp(1, 100) as u8;
        let now = self.clock.mono();
        let offset = self.local_offset(now);
        let (_day, tod) = whisker_core::time::local_parts(self.clock.unix(), offset);
        let hour = (tod.0 / 3600) as u8;
        apply_circadian_volume(base, hour, self.settings.moonlight_tint)
    }

    /// 按当前运行期设置、番茄钟阶段、天气与全部静默门控增量同步伴随环境音播放器，并巡检下班/午休催收工窗口。
    pub(in crate::runtime) fn sync_ambient_audio(&mut self) -> bool {
        let target = self.active_ambient_sound();
        let vol = self.effective_ambient_volume();
        let changed = {
            let mut ctrl = global_controller()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            ctrl.sync(target, vol)
        };
        self.poll_off_work_ritual();
        changed
    }

    /// 巡检下班/午休催收工窗口：仅在配置了 `off_work_hhmm` 且未处静默门控时每日单次弹出温柔猫味提示。
    fn poll_off_work_ritual(&mut self) {
        let Some(target) = self.settings.off_work_hhmm.as_deref() else {
            return;
        };
        let now = self.clock.mono();
        let offset = self.local_offset(now);
        let (day, tod) = whisker_core::time::local_parts(self.clock.unix(), offset);
        let hour = (tod.0 / 3600) as u8;
        let minute = ((tod.0 % 3600) / 60) as u8;
        let perc = self.world.perception();
        let gate = crate::settings::OffWorkGate {
            fullscreen: perc.has_fullscreen(),
            password_focus: perc.password_focus,
            do_not_disturb: self.settings.do_not_disturb,
        };
        let line = {
            let mut guard = OFF_WORK_GUARD
                .get_or_init(|| Mutex::new(crate::settings::OffWorkGuard::new()))
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.check(Some(target), day, hour, minute, gate)
        };
        if let Some(msg) = line {
            self.say_if_unmasked(msg.to_string(), now, 5200);
        }
    }

    /// 立刻停播当前伴随环境音循环（用于窗口关闭、系统关机等退出路径）。
    pub(in crate::runtime) fn stop_ambient_audio(&self) {
        if let Some(lock) = AMBIENT_CONTROLLER.get() {
            let mut ctrl = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            ctrl.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use whisker_core::event::WeatherKind;
    use whisker_platform::sound::{AmbientPlayerEvent, RecordingAmbientPlayer};

    use crate::settings::AmbientSoundSetting;

    use super::*;

    #[test]
    fn controller_deduplicates_identical_states_and_resyncs_on_volume_change() {
        let mut ctrl = AmbientAudioController::new(RecordingAmbientPlayer::default());
        assert_eq!(ctrl.playing(), AmbientSoundKind::Off);
        assert_eq!(ctrl.playing_volume(), 0);

        // 初始即为 Off，重复同步 Off 不触发底层调用。
        assert!(!ctrl.sync(AmbientSoundKind::Off, 60));
        assert!(ctrl.player().events().is_empty());

        // 首次切到 Rain@60% 触发合成与播放；连续同状态同音量同步全部去重。
        assert!(ctrl.sync(AmbientSoundKind::Rain, 60));
        assert!(!ctrl.sync(AmbientSoundKind::Rain, 60));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Rain);
        assert_eq!(ctrl.playing_volume(), 60);

        // 仅音量变化（60% -> 85%）应触发重新合成与平滑切换。
        assert!(ctrl.sync(AmbientSoundKind::Rain, 85));
        assert!(!ctrl.sync(AmbientSoundKind::Rain, 85));
        assert_eq!(ctrl.playing_volume(), 85);

        // 切到 Sunbeam@35% 触发一次新 Play；音量归零立刻停播。
        assert!(ctrl.sync(AmbientSoundKind::Sunbeam, 35));
        assert!(ctrl.sync(AmbientSoundKind::Sunbeam, 0));
        assert!(!ctrl.sync(AmbientSoundKind::Off, 0));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Off);
        assert_eq!(ctrl.playing_volume(), 0);

        assert_eq!(ctrl.player().events().len(), 4);
        assert!(matches!(
            ctrl.player().events()[0],
            AmbientPlayerEvent::Play {
                kind: AmbientSoundKind::Rain,
                wav_len
            } if wav_len > 44
        ));
        assert!(matches!(
            ctrl.player().events()[1],
            AmbientPlayerEvent::Play {
                kind: AmbientSoundKind::Rain,
                wav_len
            } if wav_len > 44
        ));
        assert!(matches!(
            ctrl.player().events()[2],
            AmbientPlayerEvent::Play {
                kind: AmbientSoundKind::Sunbeam,
                wav_len
            } if wav_len > 44
        ));
        assert_eq!(ctrl.player().events()[3], AmbientPlayerEvent::Stop);
    }

    #[test]
    fn controller_tracks_auto_weather_resolution_and_silent_gates() {
        let mut ctrl = AmbientAudioController::new(RecordingAmbientPlayer::default());
        let auto = AmbientSoundSetting::Auto;

        // Auto 模式下随天气 Rain -> Sunbeam -> Snow(呼噜) -> Leaves(仍呼噜去重) -> Clear(停播) 平滑切换。
        assert!(ctrl.sync(auto.resolve_kind(WeatherKind::Rain), 60));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Rain);
        assert!(ctrl.sync(auto.resolve_kind(WeatherKind::Sunbeam), 60));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Sunbeam);
        assert!(ctrl.sync(auto.resolve_kind(WeatherKind::Snow), 60));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Purr);
        assert!(!ctrl.sync(auto.resolve_kind(WeatherKind::Leaves), 60));

        assert!(ctrl.sync(auto.resolve_kind(WeatherKind::Clear), 60));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Off);
        assert_eq!(
            ctrl.player().events().last(),
            Some(&AmbientPlayerEvent::Stop)
        );
    }

    #[test]
    fn controller_applies_circadian_moonlight_scaling_with_dedup_and_floor() {
        let mut ctrl = AmbientAudioController::new(RecordingAmbientPlayer::default());

        // 白天（12:00）保持 80%。
        assert!(ctrl.sync_circadian(AmbientSoundKind::Rain, 80, 12, false));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Rain);
        assert_eq!(ctrl.playing_volume(), 80);
        // 同一白天档位（15:00）不重复重合成。
        assert!(!ctrl.sync_circadian(AmbientSoundKind::Rain, 80, 15, false));

        // 傍晚（19:00）柔化到 68%（80 * 0.85 = 68）。
        assert!(ctrl.sync_circadian(AmbientSoundKind::Rain, 80, 19, false));
        assert_eq!(ctrl.playing_volume(), 68);

        // 深夜（23:00）柔化到 50%（80 * 0.62 = 49.6 -> 50）。
        assert!(ctrl.sync_circadian(AmbientSoundKind::Rain, 80, 23, false));
        assert_eq!(ctrl.playing_volume(), 50);

        // 深夜叠加月光护眼 -> 42%（80 * 0.62 * 0.85 = 42.16 -> 42）。
        assert!(ctrl.sync_circadian(AmbientSoundKind::Rain, 80, 23, true));
        assert_eq!(ctrl.playing_volume(), 42);

        // 极低非零音量在深夜+月光护眼下仍保留 1% 下限；静音/Off 依然优先停播。
        assert!(ctrl.sync_circadian(AmbientSoundKind::Purr, 1, 23, true));
        assert_eq!(ctrl.playing_volume(), 1);
        assert!(ctrl.sync_circadian(AmbientSoundKind::Purr, 0, 12, false));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Off);
        assert_eq!(ctrl.playing_volume(), 0);
        assert!(ctrl.sync_circadian(AmbientSoundKind::Rain, 80, 12, false));
        assert!(ctrl.sync_circadian(AmbientSoundKind::Off, 80, 12, false));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Off);
    }
}
