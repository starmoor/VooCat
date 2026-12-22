//! 纯程序化伴随环境音合成器（ID-58）：零外部音频文件，纯数学生成可无缝循环的呼噜、细雨与暖阳微噪 PCM/WAV。

use std::f32::consts::{PI, TAU};

use super::{SAMPLE_RATE, dsp::Rng};

/// 伴随白噪音 / 环境音类型（零外部音频文件）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AmbientSoundKind {
    #[default]
    Off,
    /// 低频柔和呼噜声（25–26Hz 脉动 + 暖低通底噪）。
    Purr,
    /// 低通滤波细雨白噪（克制柔和雨滴质感）。
    Rain,
    /// 极轻暖风微噪（低频缓呼吸起伏）。
    Sunbeam,
}

impl AmbientSoundKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Purr => "purr",
            Self::Rain => "rain",
            Self::Sunbeam => "sunbeam",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "关",
            Self::Purr => "呼噜",
            Self::Rain => "细雨",
            Self::Sunbeam => "暖阳",
        }
    }
}

/// 昼夜音景时段分档（ID-83）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CircadianSoundBand {
    /// 白天（`07:00–17:59`）：保持设定音量，自动档推荐暖阳微噪。
    Day,
    /// 傍晚（`18:00–21:59`）：轻微柔化音量，自动档推荐细雨微噪。
    Evening,
    /// 深夜（`22:00–06:59`）：柔和降噪护耳，自动档推荐低频轻呼噜。
    Night,
}

/// 白天时段音量柔和系数（`07:00–17:59`）。
pub const CIRCADIAN_DAY_VOLUME_SCALE: f32 = 1.0;
/// 傍晚时段音量柔和系数（`18:00–21:59`）。
pub const CIRCADIAN_EVENING_VOLUME_SCALE: f32 = 0.85;
/// 深夜时段音量柔和系数（`22:00–06:59`）。
pub const CIRCADIAN_NIGHT_VOLUME_SCALE: f32 = 0.62;
/// 启用月光护眼（`moonlight_tint`）时叠乘的轻度降噪系数。
pub const CIRCADIAN_MOONLIGHT_FACTOR: f32 = 0.85;
/// 昼夜与月光叠乘后的音量系数下限，防止极静时段变成完全无声。
pub const CIRCADIAN_MIN_VOLUME_SCALE: f32 = 0.35;

/// 昼夜音景解析结果（纯计算，零外部依赖）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CircadianSoundPlan {
    pub band: CircadianSoundBand,
    pub kind: AmbientSoundKind,
    pub volume_scale: f32,
}

/// 按本地小时（`0..=23`，越界按 `mod 24` 归一）划分昼夜音景时段。
pub const fn circadian_sound_band(local_hour: u8) -> CircadianSoundBand {
    match local_hour % 24 {
        7..=17 => CircadianSoundBand::Day,
        18..=21 => CircadianSoundBand::Evening,
        _ => CircadianSoundBand::Night,
    }
}

/// 自动昼夜音景推荐音色：白天暖阳微噪、傍晚细雨微噪、深夜低频轻呼噜。
pub const fn resolve_auto_circadian_kind(local_hour: u8) -> AmbientSoundKind {
    match circadian_sound_band(local_hour) {
        CircadianSoundBand::Day => AmbientSoundKind::Sunbeam,
        CircadianSoundBand::Evening => AmbientSoundKind::Rain,
        CircadianSoundBand::Night => AmbientSoundKind::Purr,
    }
}

/// 计算指定本地小时与月光护眼开关下的音量柔和系数（保证落在 `[CIRCADIAN_MIN_VOLUME_SCALE, 1.0]`）。
pub fn circadian_volume_scale(local_hour: u8, moonlight_tint: bool) -> f32 {
    let base = match circadian_sound_band(local_hour) {
        CircadianSoundBand::Day => CIRCADIAN_DAY_VOLUME_SCALE,
        CircadianSoundBand::Evening => CIRCADIAN_EVENING_VOLUME_SCALE,
        CircadianSoundBand::Night => CIRCADIAN_NIGHT_VOLUME_SCALE,
    };
    let combined = if moonlight_tint {
        base * CIRCADIAN_MOONLIGHT_FACTOR
    } else {
        base
    };
    combined.clamp(CIRCADIAN_MIN_VOLUME_SCALE, 1.0)
}

/// 将基础音量百分比（`0..=100`）按昼夜与月光护眼系数缩放；非零输入至少保留 `1%` 防止误静音。
pub fn apply_circadian_volume(volume_pct: u8, local_hour: u8, moonlight_tint: bool) -> u8 {
    let clamped = volume_pct.min(100);
    if clamped == 0 {
        return 0;
    }
    let scaled = (f32::from(clamped) * circadian_volume_scale(local_hour, moonlight_tint)).round();
    (scaled as i32).clamp(1, 100) as u8
}

/// 解析昼夜音景建议：`Off` 保持关闭（缩放系数为 `0.0`），其余保留用户选定底噪并附加昼夜柔和系数。
pub fn resolve_circadian_soundscape(
    local_hour: u8,
    selected: AmbientSoundKind,
    moonlight_tint: bool,
) -> CircadianSoundPlan {
    let band = circadian_sound_band(local_hour);
    let volume_scale = if selected == AmbientSoundKind::Off {
        0.0
    } else {
        circadian_volume_scale(local_hour, moonlight_tint)
    };
    CircadianSoundPlan {
        band,
        kind: selected,
        volume_scale,
    }
}

/// 合成完成的可无缝循环单声道 16-bit PCM 伴随音频段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmbientLoop {
    pub kind: AmbientSoundKind,
    pub sample_rate_hz: u32,
    pub pcm: Vec<i16>,
}

impl AmbientLoop {
    /// 将单声道 16-bit PCM 封装为标准 RIFF/WAVE 字节流（零外部依赖）。
    pub fn to_wav_bytes(&self) -> Vec<u8> {
        let data_bytes = (self.pcm.len() as u32).saturating_mul(2);
        let riff_size = 36u32.saturating_add(data_bytes);
        let byte_rate = self.sample_rate_hz.saturating_mul(2);
        let mut out = Vec::with_capacity(44 + data_bytes as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&riff_size.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
        out.extend_from_slice(&1u16.to_le_bytes()); // Mono
        out.extend_from_slice(&self.sample_rate_hz.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes()); // Block align
        out.extend_from_slice(&16u16.to_le_bytes()); // Bits per sample
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_bytes.to_le_bytes());
        for &sample in &self.pcm {
            out.extend_from_slice(&sample.to_le_bytes());
        }
        out
    }
}

/// 指定采样率下的一阶低通滤波器。
struct RateLp {
    a: f32,
    y: f32,
}

impl RateLp {
    fn new(cutoff_hz: f32, sr: f32) -> Self {
        let fc = cutoff_hz.clamp(20.0, sr * 0.45);
        let rc = 1.0 / (TAU * fc);
        let dt = 1.0 / sr;
        Self {
            a: dt / (rc + dt),
            y: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        self.y += self.a * (x - self.y);
        self.y
    }
}

/// 纯数学合成指定类型与时长的可无缝循环伴随环境音（满音量 100%，首尾交叉淡入淡出防咔哒声，峰值安全限幅防爆音）。
pub fn synthesize_ambient_loop(
    kind: AmbientSoundKind,
    sample_rate_hz: u32,
    duration_ms: u32,
) -> AmbientLoop {
    synthesize_ambient_loop_with_volume(kind, sample_rate_hz, duration_ms, 100)
}

/// 纯数学合成指定类型、时长与音量百分比（`0..=100`）的可无缝循环伴随环境音（安全限幅防爆音）。
pub fn synthesize_ambient_loop_with_volume(
    kind: AmbientSoundKind,
    sample_rate_hz: u32,
    duration_ms: u32,
    volume_pct: u8,
) -> AmbientLoop {
    let sr_hz = if sample_rate_hz == 0 {
        SAMPLE_RATE
    } else {
        sample_rate_hz.clamp(8_000, 48_000)
    };
    let clamped_vol = volume_pct.min(100);
    if kind == AmbientSoundKind::Off || clamped_vol == 0 {
        return AmbientLoop {
            kind,
            sample_rate_hz: sr_hz,
            pcm: Vec::new(),
        };
    }

    let safe_ms = duration_ms.clamp(100, 15_000);
    let n = (((sr_hz as u64) * (safe_ms as u64)) / 1000).max(64) as usize;
    let xfade = ((sr_hz / 20) as usize).clamp(16, n / 4);
    let total = n + xfade;
    let sr = sr_hz as f32;

    let raw = match kind {
        AmbientSoundKind::Off => Vec::new(),
        AmbientSoundKind::Purr => synth_purr_raw(total, sr),
        AmbientSoundKind::Rain => synth_rain_raw(total, sr),
        AmbientSoundKind::Sunbeam => synth_sunbeam_raw(total, sr),
    };

    // 将尾部多生成的 `xfade` 样本与头部平滑交叉融合，确保首尾循环零咔哒声。
    let mut looped = raw[..n].to_vec();
    for i in 0..xfade {
        let t = i as f32 / xfade as f32;
        let fade_in = 0.5 - 0.5 * (PI * t).cos();
        let fade_out = 1.0 - fade_in;
        looped[i] = looped[i] * fade_in + raw[n + i] * fade_out;
    }

    let base_peak = match kind {
        AmbientSoundKind::Off => 0.0,
        AmbientSoundKind::Purr => 0.42,
        AmbientSoundKind::Rain => 0.36,
        AmbientSoundKind::Sunbeam => 0.24,
    };
    let target_peak = base_peak * (f32::from(clamped_vol) / 100.0);
    let pcm = finalize_ambient_pcm(&mut looped, target_peak);
    AmbientLoop {
        kind,
        sample_rate_hz: sr_hz,
        pcm,
    }
}

fn synth_purr_raw(total: usize, sr: f32) -> Vec<f32> {
    let mut out = vec![0.0f32; total];
    let mut rng = Rng::new(0xA101_0001);
    let mut lp1 = RateLp::new(240.0, sr);
    let mut lp2 = RateLp::new(180.0, sr);
    let mut phase = 0.0f32;

    for (i, slot) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        phase += TAU * 54.0 / sr;
        let breathe = 0.72 + 0.28 * (TAU * 0.35 * t).sin();
        let pulse = 0.40 + 0.60 * (0.5 + 0.5 * (TAU * 25.5 * t).sin()).powf(1.4);
        let tone = phase.sin() * 0.45 + (2.0 * phase).sin() * 0.18;
        let rumble = lp2.process(lp1.process(rng.next_bipolar())) * 1.45;
        *slot = (tone + rumble) * pulse * breathe;
    }
    out
}

fn synth_rain_raw(total: usize, sr: f32) -> Vec<f32> {
    let mut out = vec![0.0f32; total];
    let mut rng = Rng::new(0xA102_0002);
    let mut lp_body = RateLp::new(920.0, sr);
    let mut lp_soft = RateLp::new(640.0, sr);
    let mut lp_drop = RateLp::new(2200.0, sr);

    for (i, slot) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let n1 = rng.next_bipolar();
        let n2 = rng.next_bipolar();
        let bed = lp_soft.process(lp_body.process(n1)) * 1.35;
        let shimmer = lp_drop.process(n2) * 0.12 * (0.65 + 0.35 * (TAU * 1.8 * t).sin());
        let swell = 0.88 + 0.12 * (TAU * 0.28 * t).sin();
        *slot = (bed + shimmer) * swell;
    }
    out
}

fn synth_sunbeam_raw(total: usize, sr: f32) -> Vec<f32> {
    let mut out = vec![0.0f32; total];
    let mut rng = Rng::new(0xA103_0003);
    let mut lp1 = RateLp::new(360.0, sr);
    let mut lp2 = RateLp::new(220.0, sr);

    for (i, slot) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let breeze = lp2.process(lp1.process(rng.next_bipolar())) * 1.6;
        let warmth = (TAU * 110.0 * t).sin() * 0.04;
        let sway = 0.78 + 0.22 * (TAU * 0.25 * t).sin();
        *slot = (breeze + warmth) * sway;
    }
    out
}

/// 去直流、软限幅并归一化到温和环境音峰值（`<= 0.55` 满刻度），防止削波与爆音。
fn finalize_ambient_pcm(buf: &mut [f32], target_peak: f32) -> Vec<i16> {
    if buf.is_empty() {
        return Vec::new();
    }
    let mut sum = 0.0f64;
    for s in buf.iter_mut() {
        if !s.is_finite() {
            *s = 0.0;
        }
        sum += *s as f64;
    }
    let mean = (sum / buf.len() as f64) as f32;
    for s in buf.iter_mut() {
        *s -= mean;
    }
    let peak = buf.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    let safe_peak = target_peak.clamp(0.0, 0.55);
    let scale = if peak > 1e-6 {
        (safe_peak * i16::MAX as f32) / peak
    } else {
        0.0
    };
    let limit = (0.55 * i16::MAX as f32).round() as i32;
    buf.iter()
        .map(|&s| {
            let v = (s * scale).round() as i32;
            v.clamp(-limit, limit) as i16
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_ambient_produces_empty_pcm_and_valid_wav_header() {
        let off = synthesize_ambient_loop(AmbientSoundKind::Off, SAMPLE_RATE, 1000);
        assert!(off.pcm.is_empty());
        let wav = off.to_wav_bytes();
        assert_eq!(wav.len(), 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
    }

    #[test]
    fn all_three_ambient_kinds_synthesize_bounded_smooth_wav_loops() {
        let max_allowed_peak = (0.56 * i16::MAX as f32) as i32;
        for kind in [
            AmbientSoundKind::Purr,
            AmbientSoundKind::Rain,
            AmbientSoundKind::Sunbeam,
        ] {
            let loop_a = synthesize_ambient_loop(kind, SAMPLE_RATE, 1200);
            let loop_b = synthesize_ambient_loop(kind, SAMPLE_RATE, 1200);
            assert_eq!(loop_a, loop_b, "{kind:?} 合成必须确定性可复现");
            let expected_len = ((SAMPLE_RATE as u64 * 1200) / 1000) as usize;
            assert_eq!(loop_a.pcm.len(), expected_len);

            // 非静音且峰值严格受限，无爆音削波。
            let peak = loop_a
                .pcm
                .iter()
                .map(|&s| i32::from(s).abs())
                .max()
                .unwrap_or(0);
            assert!(peak > 500, "{kind:?} 峰值过低：{peak}");
            assert!(
                peak <= max_allowed_peak,
                "{kind:?} 峰值超出安全限幅：{peak} > {max_allowed_peak}"
            );

            // 首尾接缝跳变应小于峰值的 25%，确保无缝循环无咔哒声。
            let first = i32::from(loop_a.pcm[0]);
            let last = i32::from(*loop_a.pcm.last().unwrap());
            let seam_jump = (first - last).abs();
            assert!(
                seam_jump <= (peak / 4).max(1200),
                "{kind:?} 首尾衔接跳变过大：first={first} last={last} jump={seam_jump} peak={peak}"
            );

            // 校验 RIFF/WAVE 封装字节流头与长度一致。
            let wav = loop_a.to_wav_bytes();
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert_eq!(&wav[12..16], b"fmt ");
            assert_eq!(&wav[36..40], b"data");
            let data_size = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
            assert_eq!(data_size, loop_a.pcm.len() * 2);
            assert_eq!(wav.len(), 44 + data_size);
        }
    }

    #[test]
    fn ambient_volume_scaling_is_strictly_monotonic_and_bounded() {
        let max_allowed_peak = (0.56 * i16::MAX as f32) as i32;
        for kind in [
            AmbientSoundKind::Purr,
            AmbientSoundKind::Rain,
            AmbientSoundKind::Sunbeam,
        ] {
            let zero = synthesize_ambient_loop_with_volume(kind, SAMPLE_RATE, 400, 0);
            assert!(zero.pcm.is_empty());

            let mut prev_peak = 0i32;
            for vol in [10u8, 35, 60, 85, 100] {
                let seg = synthesize_ambient_loop_with_volume(kind, SAMPLE_RATE, 400, vol);
                let peak = seg
                    .pcm
                    .iter()
                    .map(|&s| i32::from(s).abs())
                    .max()
                    .unwrap_or(0);
                assert!(
                    peak > prev_peak,
                    "{kind:?} 音量 {vol}% 峰值应严格高于前档：peak={peak} prev={prev_peak}"
                );
                assert!(
                    peak <= max_allowed_peak,
                    "{kind:?} 音量 {vol}% 峰值超限：{peak} > {max_allowed_peak}"
                );
                prev_peak = peak;
            }
        }
    }

    #[test]
    fn circadian_soundscape_bands_moonlight_and_floor_guards() {
        for h in 7u8..=17 {
            assert_eq!(circadian_sound_band(h), CircadianSoundBand::Day);
            assert_eq!(resolve_auto_circadian_kind(h), AmbientSoundKind::Sunbeam);
            assert!((circadian_volume_scale(h, false) - 1.0).abs() < 1e-6);
        }
        for h in 18u8..=21 {
            assert_eq!(circadian_sound_band(h), CircadianSoundBand::Evening);
            assert_eq!(resolve_auto_circadian_kind(h), AmbientSoundKind::Rain);
            assert!((circadian_volume_scale(h, false) - 0.85).abs() < 1e-6);
        }
        for h in [22u8, 23, 0, 1, 6] {
            assert_eq!(circadian_sound_band(h), CircadianSoundBand::Night);
            assert_eq!(resolve_auto_circadian_kind(h), AmbientSoundKind::Purr);
            assert!((circadian_volume_scale(h, false) - 0.62).abs() < 1e-6);
        }

        // 月光护眼在深夜进一步柔和降噪，但严格不低于下限且非零音量不会归零。
        let night_moon = circadian_volume_scale(23, true);
        assert!((CIRCADIAN_MIN_VOLUME_SCALE..0.62).contains(&night_moon));
        assert_eq!(apply_circadian_volume(0, 23, true), 0);
        assert_eq!(apply_circadian_volume(1, 23, true), 1);
        assert_eq!(apply_circadian_volume(100, 12, false), 100);
        assert_eq!(apply_circadian_volume(100, 19, false), 85);
        assert_eq!(apply_circadian_volume(100, 23, false), 62);
        assert_eq!(apply_circadian_volume(100, 23, true), 53);

        // Off 保持关闭，其余底噪保留原音色并附带缩放系数。
        let off = resolve_circadian_soundscape(23, AmbientSoundKind::Off, true);
        assert_eq!(off.kind, AmbientSoundKind::Off);
        assert_eq!(off.volume_scale, 0.0);
        let rain = resolve_circadian_soundscape(19, AmbientSoundKind::Rain, false);
        assert_eq!(rain.band, CircadianSoundBand::Evening);
        assert_eq!(rain.kind, AmbientSoundKind::Rain);
        assert!((rain.volume_scale - 0.85).abs() < 1e-6);
    }
}
