//! 运行时伴随环境音循环驱动（ID-58）：按 `App::active_ambient_sound()` 增量同步播放器状态，仅在目标声景变化时切换或停播，静默态与退出时立刻静音。

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

use whisker_platform::sound::{
    AmbientPlayer, AmbientSoundKind, SAMPLE_RATE, SystemAmbientPlayer, synthesize_ambient_loop,
};

use super::App;

/// 单段可无缝循环的环境音合成时长（毫秒），兼顾首播响应速度与听感自然度。
pub(super) const AMBIENT_LOOP_DURATION_MS: u32 = 2_400;

/// 增量式伴随环境音控制器：仅在目标声景变化时驱动底层播放器，并按声景缓存 WAV 字节流避免重复合成。
pub(in crate::runtime) struct AmbientAudioController<P: AmbientPlayer> {
    player: P,
    playing: AmbientSoundKind,
    wav_cache: HashMap<AmbientSoundKind, Vec<u8>>,
}

impl<P: AmbientPlayer> AmbientAudioController<P> {
    pub(in crate::runtime) fn new(player: P) -> Self {
        Self {
            player,
            playing: AmbientSoundKind::Off,
            wav_cache: HashMap::new(),
        }
    }

    /// 增量同步到目标声景；若目标未变化则返回 `false` 且不触发任何播放器调用。
    pub(in crate::runtime) fn sync(&mut self, target: AmbientSoundKind) -> bool {
        if self.playing == target {
            return false;
        }
        if target == AmbientSoundKind::Off {
            self.player.stop();
            self.playing = AmbientSoundKind::Off;
            return true;
        }
        let wav = self
            .wav_cache
            .entry(target)
            .or_insert_with(|| {
                synthesize_ambient_loop(target, SAMPLE_RATE, AMBIENT_LOOP_DURATION_MS)
                    .to_wav_bytes()
            })
            .clone();
        self.player.play_loop(target, wav);
        self.playing = target;
        true
    }

    /// 立刻停止播放并复位状态。
    pub(super) fn stop(&mut self) {
        self.sync(AmbientSoundKind::Off);
    }

    #[cfg(test)]
    pub(super) fn playing(&self) -> AmbientSoundKind {
        self.playing
    }

    #[cfg(test)]
    pub(in crate::runtime) fn player(&self) -> &P {
        &self.player
    }
}

static AMBIENT_CONTROLLER: OnceLock<Mutex<AmbientAudioController<SystemAmbientPlayer>>> =
    OnceLock::new();

fn global_controller() -> &'static Mutex<AmbientAudioController<SystemAmbientPlayer>> {
    AMBIENT_CONTROLLER
        .get_or_init(|| Mutex::new(AmbientAudioController::new(SystemAmbientPlayer::new())))
}

impl App {
    /// 按当前运行期设置、天气与全部静默门控增量同步伴随环境音播放器；状态变更时返回 `true`。
    pub(in crate::runtime) fn sync_ambient_audio(&self) -> bool {
        let target = self.active_ambient_sound();
        let mut ctrl = global_controller()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        ctrl.sync(target)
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
    fn controller_deduplicates_identical_states_and_switches_cleanly() {
        let mut ctrl = AmbientAudioController::new(RecordingAmbientPlayer::default());
        assert_eq!(ctrl.playing(), AmbientSoundKind::Off);

        // 初始即为 Off，重复同步 Off 不触发底层调用。
        assert!(!ctrl.sync(AmbientSoundKind::Off));
        assert!(ctrl.player().events().is_empty());

        // 首次切到 Rain 触发合成与播放；连续同状态同步全部去重。
        assert!(ctrl.sync(AmbientSoundKind::Rain));
        assert!(!ctrl.sync(AmbientSoundKind::Rain));
        assert!(!ctrl.sync(AmbientSoundKind::Rain));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Rain);

        // 切到 Sunbeam 仅触发一次新 Play；切回 Rain 复用缓存并触发一次 Play。
        assert!(ctrl.sync(AmbientSoundKind::Sunbeam));
        assert!(ctrl.sync(AmbientSoundKind::Rain));
        assert_eq!(ctrl.player().events().len(), 3);

        // 停播仅触发一次 Stop；重复停播不产生多余调用。
        assert!(ctrl.sync(AmbientSoundKind::Off));
        assert!(!ctrl.sync(AmbientSoundKind::Off));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Off);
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
                kind: AmbientSoundKind::Sunbeam,
                wav_len
            } if wav_len > 44
        ));
        assert!(matches!(
            ctrl.player().events()[2],
            AmbientPlayerEvent::Play {
                kind: AmbientSoundKind::Rain,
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
        assert!(ctrl.sync(auto.resolve_kind(WeatherKind::Rain)));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Rain);
        assert!(ctrl.sync(auto.resolve_kind(WeatherKind::Sunbeam)));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Sunbeam);
        assert!(ctrl.sync(auto.resolve_kind(WeatherKind::Snow)));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Purr);
        // 落叶与飘雪在 Auto 下均解析为呼噜，不应重复触发播放。
        assert!(!ctrl.sync(auto.resolve_kind(WeatherKind::Leaves)));

        // 放晴或进入静音/全屏/密码框等静默态（目标变为 Off）时立刻停播。
        assert!(ctrl.sync(auto.resolve_kind(WeatherKind::Clear)));
        assert_eq!(ctrl.playing(), AmbientSoundKind::Off);
        assert_eq!(
            ctrl.player().events().last(),
            Some(&AmbientPlayerEvent::Stop)
        );
    }
}
