//! Windows 异步音效播放后端：基于 Win32 `waveOut` API（零外部依赖）。
//! 音频请求经有界通道投递至轻量后台线程，永不阻塞宠物 UI 与渲染主循环；
//! 合成后的 PCM 按 `SoundCue` 缓存在线程内，并在软件侧叠加 `gain * volume` 饱和缩放后播放。

use std::{
    collections::HashMap,
    sync::{OnceLock, mpsc},
    time::{Duration, Instant},
};

use whisker_core::sound::SoundCue;
use whisker_platform::sound::{SAMPLE_RATE, synthesize_pcm};
use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE,
    waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader,
    waveOutWrite,
};
use windows::Win32::Media::MMSYSERR_NOERROR;
use windows::core::PSTR;

/// 同时在播的最大缓冲路数，防止连打键盘或连续点击互相切断，同时控制内存占用。
const MAX_CONCURRENT: usize = 4;
/// 请求队列容量，超出时丢弃新请求以保证 UI 线程零阻塞。
const QUEUE_CAPACITY: usize = 16;
/// 有在播缓冲时轮询 `WHDR_DONE` 的间隔。
const POLL_INTERVAL: Duration = Duration::from_millis(20);
/// 全部播放完成后保持音频设备打开的闲置时间：
/// 避免刚播完就 `waveOutReset/Close` 截断 RDP 远程音频尾部缓冲，也减少频繁重开音频通道的唤醒延迟。
const IDLE_CLOSE_AFTER: Duration = Duration::from_secs(15);

struct PlayReq {
    cue: SoundCue,
    gain: f32,
    volume: u8,
    muted: bool,
}

static AUDIO_TX: OnceLock<mpsc::SyncSender<PlayReq>> = OnceLock::new();

/// 异步触发一次音效播放；静音、零音量或非正增益时直接返回，永不阻塞调用线程。
pub(crate) fn play(cue: SoundCue, gain: f32, volume: u8, muted: bool) {
    if muted || volume == 0 || !gain.is_finite() || gain <= 0.0 {
        return;
    }
    let tx = AUDIO_TX.get_or_init(spawn_audio_thread);
    let _ = tx.try_send(PlayReq {
        cue,
        gain,
        volume,
        muted,
    });
}

/// 纯软件侧增益与音量缩放，输出饱和钳制到 `i16::MIN..=i16::MAX`；静音或零音量返回空。
pub(crate) fn scale_pcm(src: &[i16], gain: f32, volume: u8, muted: bool) -> Vec<i16> {
    if src.is_empty() || muted || volume == 0 || !gain.is_finite() || gain <= 0.0 {
        return Vec::new();
    }
    let factor = gain.clamp(0.0, 1.0) * (f32::from(volume.min(100)) / 100.0);
    if factor <= 0.0 {
        return Vec::new();
    }
    src.iter()
        .map(|&s| {
            (f32::from(s) * factor)
                .round()
                .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
        })
        .collect()
}

fn spawn_audio_thread() -> mpsc::SyncSender<PlayReq> {
    let (tx, rx) = mpsc::sync_channel::<PlayReq>(QUEUE_CAPACITY);
    let _ = std::thread::Builder::new()
        .name("voocat-audio".into())
        .spawn(move || audio_loop(rx));
    tx
}

/// 堆上固定的在播缓冲：保证 `WAVEHDR` 与 PCM 采样缓冲区地址在 `WHDR_DONE` 回收前永不移动。
struct InFlightWave {
    header: Box<WAVEHDR>,
    _samples: Box<[i16]>,
}

struct WaveDevice {
    handle: HWAVEOUT,
}

impl WaveDevice {
    fn open() -> Result<Self, u32> {
        let fmt = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: SAMPLE_RATE,
            nAvgBytesPerSec: SAMPLE_RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut handle = HWAVEOUT::default();
        // SAFETY: `handle` 与 `fmt` 均为本栈有效对齐指针，`CALLBACK_NULL` 不触发异步回调。
        let rc = unsafe {
            waveOutOpen(
                Some(&mut handle),
                WAVE_MAPPER,
                &fmt,
                None,
                None,
                CALLBACK_NULL,
            )
        };
        if rc == MMSYSERR_NOERROR {
            Ok(Self { handle })
        } else {
            Err(rc)
        }
    }

    fn write(&self, samples: Vec<i16>) -> Result<InFlightWave, u32> {
        let mut boxed: Box<[i16]> = samples.into_boxed_slice();
        let byte_len = boxed.len().saturating_mul(std::mem::size_of::<i16>()) as u32;
        let mut header = Box::new(WAVEHDR {
            lpData: PSTR(boxed.as_mut_ptr().cast::<u8>()),
            dwBufferLength: byte_len,
            ..Default::default()
        });
        let hdr_size = std::mem::size_of::<WAVEHDR>() as u32;
        // SAFETY: `header` 与 `boxed` 均在堆上固定，且 `InFlightWave` 在 `WHDR_DONE` 并解除准备前不会释放。
        let prep = unsafe { waveOutPrepareHeader(self.handle, &mut *header, hdr_size) };
        if prep != MMSYSERR_NOERROR {
            return Err(prep);
        }
        let written = unsafe { waveOutWrite(self.handle, &mut *header, hdr_size) };
        if written != MMSYSERR_NOERROR {
            unsafe {
                let _ = waveOutUnprepareHeader(self.handle, &mut *header, hdr_size);
            }
            return Err(written);
        }
        Ok(InFlightWave {
            header,
            _samples: boxed,
        })
    }

    fn reap_done(&self, in_flight: &mut Vec<InFlightWave>) {
        let hdr_size = std::mem::size_of::<WAVEHDR>() as u32;
        in_flight.retain_mut(|wave| {
            let done = (wave.header.dwFlags & WHDR_DONE) != 0;
            if done {
                // SAFETY: 驱动已置位 `WHDR_DONE`，不再读写缓冲，可安全解除准备并随后释放。
                unsafe {
                    let _ = waveOutUnprepareHeader(self.handle, &mut *wave.header, hdr_size);
                }
                false
            } else {
                true
            }
        });
    }

    fn close(self, in_flight: &mut Vec<InFlightWave>) {
        let hdr_size = std::mem::size_of::<WAVEHDR>() as u32;
        // SAFETY: 仅在仍有未完成缓冲时才调用 `waveOutReset`，正常空闲关闭直接 `waveOutClose`
        // 以避免冲掉远程音频（RDP）尚未播完的尾部缓冲。
        unsafe {
            if !in_flight.is_empty() {
                let _ = waveOutReset(self.handle);
                for wave in in_flight.drain(..) {
                    let mut hdr = wave.header;
                    let _ = waveOutUnprepareHeader(self.handle, &mut *hdr, hdr_size);
                }
            }
            let _ = waveOutClose(self.handle);
        }
    }
}

fn audio_loop(rx: mpsc::Receiver<PlayReq>) {
    let mut cache: HashMap<SoundCue, Vec<i16>> = HashMap::new();
    let mut device: Option<WaveDevice> = None;
    let mut in_flight: Vec<InFlightWave> = Vec::with_capacity(MAX_CONCURRENT);
    let mut idle_since: Option<Instant> = None;
    let mut open_warned = false;

    loop {
        let wait = if !in_flight.is_empty() {
            POLL_INTERVAL
        } else if device.is_some() {
            idle_since
                .map(|since| IDLE_CLOSE_AFTER.saturating_sub(since.elapsed()))
                .unwrap_or(IDLE_CLOSE_AFTER)
                .max(Duration::from_millis(50))
        } else {
            Duration::from_secs(60)
        };

        match rx.recv_timeout(wait) {
            Ok(req) => {
                if let Some(dev) = device.as_ref() {
                    dev.reap_done(&mut in_flight);
                }
                if in_flight.len() >= MAX_CONCURRENT {
                    continue;
                }
                let raw = cache
                    .entry(req.cue)
                    .or_insert_with(|| synthesize_pcm(req.cue));
                let scaled = scale_pcm(raw, req.gain, req.volume, req.muted);
                if scaled.is_empty() {
                    continue;
                }
                if device.is_none() {
                    match WaveDevice::open() {
                        Ok(dev) => {
                            open_warned = false;
                            device = Some(dev);
                        }
                        Err(code) => {
                            if !open_warned {
                                open_warned = true;
                                eprintln!(
                                    "[voocat-audio] 打开 Windows 音频输出设备失败（code={code}），音效将静默降级"
                                );
                            }
                            continue;
                        }
                    }
                }
                let write_res = device.as_ref().map(|dev| dev.write(scaled.clone()));
                match write_res {
                    Some(Ok(wave)) => {
                        idle_since = None;
                        in_flight.push(wave);
                    }
                    Some(Err(code)) => {
                        // 设备可能因 RDP 断连重连或声卡切换失效：关闭旧句柄并立刻重开自愈一次。
                        if let Some(broken) = device.take() {
                            broken.close(&mut in_flight);
                        }
                        idle_since = None;
                        match WaveDevice::open()
                            .and_then(|dev| dev.write(scaled).map(|wave| (dev, wave)))
                        {
                            Ok((dev, wave)) => {
                                open_warned = false;
                                device = Some(dev);
                                in_flight.push(wave);
                            }
                            Err(retry_code) => {
                                eprintln!(
                                    "[voocat-audio] 写入音频缓冲失败（code={code}，重开重试 code={retry_code}）"
                                );
                            }
                        }
                    }
                    None => {}
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(dev) = device.as_ref() {
                    dev.reap_done(&mut in_flight);
                }
                if in_flight.is_empty() && device.is_some() {
                    match idle_since {
                        None => {
                            // 刚播完最后一帧：开始真正计满 IDLE_CLOSE_AFTER 再关设备，
                            // 绝不在 WHDR_DONE 同一拍立刻 reset/close。
                            idle_since = Some(Instant::now());
                        }
                        Some(since) if since.elapsed() >= IDLE_CLOSE_AFTER => {
                            if let Some(dev) = device.take() {
                                dev.close(&mut in_flight);
                            }
                            idle_since = None;
                        }
                        Some(_) => {}
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    if let Some(dev) = device.take() {
        dev.close(&mut in_flight);
    }
}

#[cfg(test)]
mod tests {
    use super::scale_pcm;

    #[test]
    fn scale_pcm_handles_mute_zero_and_clamping() {
        let src = [i16::MIN, -1000, 0, 1000, i16::MAX];
        assert!(scale_pcm(&src, 1.0, 80, true).is_empty());
        assert!(scale_pcm(&src, 1.0, 0, false).is_empty());
        assert!(scale_pcm(&src, 0.0, 80, false).is_empty());
        assert!(scale_pcm(&src, -0.5, 80, false).is_empty());
        assert!(scale_pcm(&src, f32::NAN, 80, false).is_empty());

        let half = scale_pcm(&src, 0.5, 100, false);
        assert_eq!(half[1], -500);
        assert_eq!(half[2], 0);
        assert_eq!(half[3], 500);

        let clamped = scale_pcm(&src, 2.0, 150, false);
        assert_eq!(clamped[0], i16::MIN);
        assert_eq!(clamped[4], i16::MAX);
    }
}
