//! 跨平台伴随环境音循环播放后端（ID-58）：Windows 侧基于 Win32 `PlaySoundW` 异步内存 WAV 循环（切歌/停播即刻生效、零句柄与缓冲泄漏），非 Windows 侧提供无副作用安全桩与录制器供离线单测校验。

use super::ambient::AmbientSoundKind;

/// 伴随环境音播放动作记录，供跨平台单元测试校验启停与切换序列。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AmbientPlayerEvent {
    Play {
        kind: AmbientSoundKind,
        wav_len: usize,
    },
    Stop,
}

/// 伴随环境音循环播放器抽象：支持从内存 WAV 字节流异步循环播放与立刻停播。
pub trait AmbientPlayer {
    /// 启动或切换到新的内存 WAV 循环；传入 `Off` 或空音频时应立刻停播。
    fn play_loop(&mut self, kind: AmbientSoundKind, wav_bytes: Vec<u8>);
    /// 立刻停止当前循环播放并释放占用的内存缓冲。
    fn stop(&mut self);

    /// 按音量百分比（`0..=100`）即时合成并循环播放；静音或 `Off` 时立刻停播。
    fn play_ambient_with_volume(
        &mut self,
        kind: AmbientSoundKind,
        sample_rate_hz: u32,
        duration_ms: u32,
        volume_pct: u8,
    ) {
        if kind == AmbientSoundKind::Off || volume_pct == 0 {
            self.stop();
            return;
        }
        let wav = super::ambient::synthesize_ambient_loop_with_volume(
            kind,
            sample_rate_hz,
            duration_ms,
            volume_pct,
        )
        .to_wav_bytes();
        self.play_loop(kind, wav);
    }

    /// 按本地小时与月光护眼开关自动应用昼夜柔和音量缩放后循环播放；静音或 `Off` 时立刻停播。
    fn play_ambient_for_circadian(
        &mut self,
        kind: AmbientSoundKind,
        local_hour: u8,
        moonlight_tint: bool,
        sample_rate_hz: u32,
        duration_ms: u32,
        base_volume_pct: u8,
    ) {
        let vol =
            super::ambient::apply_circadian_volume(base_volume_pct, local_hour, moonlight_tint);
        self.play_ambient_with_volume(kind, sample_rate_hz, duration_ms, vol);
    }
}

/// 测试用无副作用录制播放器：记录全部 `Play`/`Stop` 调用而不访问真实音频设备。
#[derive(Debug, Default)]
pub struct RecordingAmbientPlayer {
    events: Vec<AmbientPlayerEvent>,
    playing: AmbientSoundKind,
}

impl RecordingAmbientPlayer {
    pub fn events(&self) -> &[AmbientPlayerEvent] {
        &self.events
    }

    pub fn playing(&self) -> AmbientSoundKind {
        self.playing
    }
}

impl AmbientPlayer for RecordingAmbientPlayer {
    fn play_loop(&mut self, kind: AmbientSoundKind, wav_bytes: Vec<u8>) {
        if kind == AmbientSoundKind::Off || wav_bytes.len() <= 44 {
            self.stop();
            return;
        }
        self.playing = kind;
        self.events.push(AmbientPlayerEvent::Play {
            kind,
            wav_len: wav_bytes.len(),
        });
    }

    fn stop(&mut self) {
        self.playing = AmbientSoundKind::Off;
        self.events.push(AmbientPlayerEvent::Stop);
    }
}

#[cfg(windows)]
mod imp {
    use core::ffi::c_void;

    use super::{AmbientPlayer, AmbientSoundKind};

    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;
    const SND_LOOP: u32 = 0x0008;

    #[link(name = "winmm")]
    unsafe extern "system" {
        fn PlaySoundW(psz_sound: *const u16, hmod: *mut c_void, fdw_sound: u32) -> i32;
    }

    /// Windows 真机伴随环境音播放器：将 WAV 缓冲固定在堆上，供 `PlaySoundW` 异步循环读取，
    /// 切歌、停播与 `Drop` 时先同步停播再释放旧缓冲，避免悬垂指针与内存/句柄泄漏。
    #[derive(Debug, Default)]
    pub struct SystemAmbientPlayer {
        active_buffer: Option<Box<[u8]>>,
        current: AmbientSoundKind,
    }

    impl SystemAmbientPlayer {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn current(&self) -> AmbientSoundKind {
            self.current
        }
    }

    impl AmbientPlayer for SystemAmbientPlayer {
        fn play_loop(&mut self, kind: AmbientSoundKind, wav_bytes: Vec<u8>) {
            if kind == AmbientSoundKind::Off || wav_bytes.len() <= 44 {
                self.stop();
                return;
            }
            // 先立刻停止旧循环，确保 winmm 不再访问旧缓冲后再替换内存。
            self.stop();
            let boxed = wav_bytes.into_boxed_slice();
            let ptr = boxed.as_ptr().cast::<u16>();
            self.active_buffer = Some(boxed);
            // SAFETY: `active_buffer` 在堆上固定且在本对象 `stop()` / `Drop` 前不会移动或释放，
            // `SND_MEMORY | SND_ASYNC | SND_LOOP | SND_NODEFAULT` 仅异步只读该 RIFF/WAVE 缓冲。
            let ok = unsafe {
                PlaySoundW(
                    ptr,
                    core::ptr::null_mut(),
                    SND_MEMORY | SND_ASYNC | SND_LOOP | SND_NODEFAULT,
                )
            };
            if ok != 0 {
                self.current = kind;
            } else {
                self.active_buffer = None;
                self.current = AmbientSoundKind::Off;
            }
        }

        fn stop(&mut self) {
            if self.active_buffer.is_some() || self.current != AmbientSoundKind::Off {
                // SAFETY: 传入空指针会同步停止当前异步循环播放，随后释放堆缓冲安全无悬垂引用。
                unsafe {
                    let _ = PlaySoundW(core::ptr::null(), core::ptr::null_mut(), 0);
                }
            }
            self.active_buffer = None;
            self.current = AmbientSoundKind::Off;
        }
    }

    impl Drop for SystemAmbientPlayer {
        fn drop(&mut self) {
            self.stop();
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{AmbientPlayer, AmbientSoundKind};

    /// 非 Windows 平台无副作用安全桩：仅维护当前状态与缓冲长度，供 macOS/Linux 离线编译与单测使用。
    #[derive(Debug, Default)]
    pub struct SystemAmbientPlayer {
        active_len: usize,
        current: AmbientSoundKind,
    }

    impl SystemAmbientPlayer {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn current(&self) -> AmbientSoundKind {
            self.current
        }
    }

    impl AmbientPlayer for SystemAmbientPlayer {
        fn play_loop(&mut self, kind: AmbientSoundKind, wav_bytes: Vec<u8>) {
            if kind == AmbientSoundKind::Off || wav_bytes.len() <= 44 {
                self.stop();
                return;
            }
            self.current = kind;
            self.active_len = wav_bytes.len();
        }

        fn stop(&mut self) {
            self.current = AmbientSoundKind::Off;
            self.active_len = 0;
        }
    }
}

pub use imp::SystemAmbientPlayer;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::{SAMPLE_RATE, synthesize_ambient_loop};

    #[test]
    fn recording_and_system_player_handle_play_switch_and_stop() {
        let rain_wav =
            synthesize_ambient_loop(AmbientSoundKind::Rain, SAMPLE_RATE, 300).to_wav_bytes();
        let purr_wav =
            synthesize_ambient_loop(AmbientSoundKind::Purr, SAMPLE_RATE, 300).to_wav_bytes();

        let mut rec = RecordingAmbientPlayer::default();
        rec.play_loop(AmbientSoundKind::Rain, rain_wav.clone());
        assert_eq!(rec.playing(), AmbientSoundKind::Rain);
        rec.play_loop(AmbientSoundKind::Purr, purr_wav.clone());
        assert_eq!(rec.playing(), AmbientSoundKind::Purr);
        rec.play_loop(AmbientSoundKind::Off, Vec::new());
        assert_eq!(rec.playing(), AmbientSoundKind::Off);
        rec.stop();
        assert_eq!(
            rec.events(),
            &[
                AmbientPlayerEvent::Play {
                    kind: AmbientSoundKind::Rain,
                    wav_len: rain_wav.len(),
                },
                AmbientPlayerEvent::Play {
                    kind: AmbientSoundKind::Purr,
                    wav_len: purr_wav.len(),
                },
                AmbientPlayerEvent::Stop,
                AmbientPlayerEvent::Stop,
            ]
        );

        let mut sys = SystemAmbientPlayer::new();
        assert_eq!(sys.current(), AmbientSoundKind::Off);
        sys.play_loop(AmbientSoundKind::Rain, rain_wav);
        assert_eq!(sys.current(), AmbientSoundKind::Rain);
        sys.stop();
        assert_eq!(sys.current(), AmbientSoundKind::Off);
    }

    #[test]
    fn circadian_player_helper_scales_volume_and_stops_on_off_or_zero() {
        let mut rec = RecordingAmbientPlayer::default();
        rec.play_ambient_for_circadian(AmbientSoundKind::Rain, 12, false, SAMPLE_RATE, 200, 80);
        assert_eq!(rec.playing(), AmbientSoundKind::Rain);
        rec.play_ambient_for_circadian(AmbientSoundKind::Purr, 23, true, SAMPLE_RATE, 200, 80);
        assert_eq!(rec.playing(), AmbientSoundKind::Purr);
        rec.play_ambient_for_circadian(AmbientSoundKind::Purr, 23, true, SAMPLE_RATE, 200, 0);
        assert_eq!(rec.playing(), AmbientSoundKind::Off);
        rec.play_ambient_for_circadian(AmbientSoundKind::Off, 12, false, SAMPLE_RATE, 200, 80);
        assert_eq!(rec.playing(), AmbientSoundKind::Off);
        assert_eq!(rec.events().len(), 4);
    }
}
