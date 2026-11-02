//! 跨平台程序化音频合成契约（22050Hz 16-bit 单声道 PCM，零外部依赖）。
//! 由 `pet-art` 填充各 `SoundCue` 的柔和猫叫与拟音合成算法，供 Windows / macOS 平台后端共用。

use whisker_core::sound::SoundCue;

/// 统一采样率（Hz）：兼顾柔和人耳频段与低内存占用。
pub const SAMPLE_RATE: u32 = 22_050;

/// 为指定语义音效合成单声道 16-bit PCM 样本（占位实现，待 `pet-art` R15 补齐全部 13 种音色）。
pub fn synthesize_pcm(_cue: SoundCue) -> Vec<i16> {
    Vec::new()
}
