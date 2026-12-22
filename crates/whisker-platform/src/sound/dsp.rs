//! 纯 Rust 零依赖轻量音频 DSP 原语：确定性噪声、一阶低通、二阶共振峰/带通滤波与去爆音归一化。

use std::f32::consts::{PI, TAU};

use super::SAMPLE_RATE;

/// 采样率浮点值。
pub(super) const SR: f32 = SAMPLE_RATE as f32;

/// 轻量固定种子 xorshift32 PRNG，确保全部音效 100% 确定性可复现。
pub(super) struct Rng(u32);

impl Rng {
    pub(super) const fn new(seed: u32) -> Self {
        Self(if seed == 0 { 0x9E37_79B9 } else { seed })
    }

    #[inline]
    pub(super) fn next_bipolar(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        // 映射到 [-1.0, 1.0]
        ((x >> 8) as f32 / ((1u32 << 24) as f32)) * 2.0 - 1.0
    }
}

/// 一阶低通滤波器，用于平滑噪声和柔化音色高频毛刺。
pub(super) struct OnePoleLp {
    a: f32,
    y: f32,
}

impl OnePoleLp {
    pub(super) fn new(cutoff_hz: f32) -> Self {
        let a = lp_alpha(cutoff_hz);
        Self { a, y: 0.0 }
    }

    #[inline]
    pub(super) fn process(&mut self, x: f32) -> f32 {
        self.y += self.a * (x - self.y);
        self.y
    }
}

fn lp_alpha(cutoff_hz: f32) -> f32 {
    let fc = cutoff_hz.clamp(20.0, SR * 0.45);
    let rc = 1.0 / (TAU * fc);
    let dt = 1.0 / SR;
    dt / (rc + dt)
}

/// 二阶常峰增益带通/共振峰滤波器（Audio EQ Cookbook），用于猫叫共振峰与纸箱沙沙质感。
pub(super) struct BandPass {
    b0: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl BandPass {
    pub(super) fn new(freq_hz: f32, q: f32) -> Self {
        let mut bp = Self {
            b0: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        };
        bp.tune(freq_hz, q);
        bp
    }

    pub(super) fn tune(&mut self, freq_hz: f32, q: f32) {
        let f = freq_hz.clamp(40.0, SR * 0.45);
        let q = q.max(0.4);
        let w0 = TAU * f / SR;
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        self.b0 = alpha / a0;
        self.b2 = -alpha / a0;
        self.a1 = (-2.0 * w0.cos()) / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    #[inline]
    pub(super) fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// 柔滑起落包络：`attack` 淡入、`release` 淡出（均为归一化时间 `0..=1`）。
#[inline]
pub(super) fn soft_env(u: f32, attack: f32, release: f32) -> f32 {
    let a = if attack > 0.0 && u < attack {
        0.5 - 0.5 * (PI * (u / attack)).cos()
    } else {
        1.0
    };
    let r = if release > 0.0 && u > 1.0 - release {
        0.5 - 0.5 * (PI * ((1.0 - u) / release)).cos()
    } else {
        1.0
    };
    (a * r).clamp(0.0, 1.0)
}

/// 线性插值。
#[inline]
pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

/// 按毫秒数计算样本长度。
#[inline]
pub(super) fn ms_to_samples(ms: u32) -> usize {
    ((SAMPLE_RATE as u64 * ms as u64) / 1000).max(1) as usize
}

/// 统一后处理：清除非有限值 → 去直流偏移 → 首尾至少 6ms 余弦淡入淡出（消爆音）→ 峰值归一化到 `target_peak` 并转 16-bit PCM。
pub(super) fn finalize_pcm(buf: &mut [f32], target_peak: f32) -> Vec<i16> {
    finalize_pcm_scaled(buf, target_peak, 1.0)
}

/// 带音量系数（`0.0..=1.0`，非有限或 `<= 0.0` 时输出全静音）的统一后处理，确保零爆音与安全峰值限幅。
pub(super) fn finalize_pcm_scaled(buf: &mut [f32], target_peak: f32, volume: f32) -> Vec<i16> {
    if buf.is_empty() {
        return Vec::new();
    }
    let vol = if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if vol <= 0.0 {
        return vec![0i16; buf.len()];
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

    // 至少 6ms 首尾平滑余弦淡入淡出，消除起止爆音（click）
    let fade = ms_to_samples(6).min(buf.len() / 2);
    for i in 0..fade {
        let k = 0.5 - 0.5 * (PI * (i as f32) / (fade as f32)).cos();
        buf[i] *= k;
        let tail_idx = buf.len() - 1 - i;
        buf[tail_idx] *= k;
    }
    // 首尾样本精确归零
    buf[0] = 0.0;
    if let Some(last) = buf.last_mut() {
        *last = 0.0;
    }

    let peak = buf.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    let safe_target = target_peak.clamp(0.65, 0.88) * vol;
    let scale = if peak > 1e-6 {
        (safe_target * i16::MAX as f32) / peak
    } else {
        0.0
    };
    let limit = (0.88 * i16::MAX as f32).round();
    buf.iter()
        .map(|&s| {
            let v = (s * scale).round();
            v.clamp(-limit, limit) as i16
        })
        .collect()
}

/// 将单声道 16-bit PCM 封装为标准 RIFF/WAVE 字节流（零外部依赖）。
pub(super) fn pcm_to_wav_bytes(pcm: &[i16], sample_rate_hz: u32) -> Vec<u8> {
    let data_bytes = (pcm.len() as u32).saturating_mul(2);
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate_hz.saturating_mul(2);
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&1u16.to_le_bytes()); // Mono
    out.extend_from_slice(&sample_rate_hz.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // Block align
    out.extend_from_slice(&16u16.to_le_bytes()); // Bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &sample in pcm {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}
