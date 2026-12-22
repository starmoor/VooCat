//! 13 种程序化音效 PCM 工程指标（时长、确定性、峰值、RMS、起止归零与互异性）测试。

use super::*;

#[test]
fn all_thirteen_cues_meet_audio_engineering_standards() {
    let min_len = (SAMPLE_RATE as usize * 20) / 1000;
    let max_len = (SAMPLE_RATE as usize * 600) / 1000;
    let lo_peak = (0.65 * i16::MAX as f32) as i32;
    let hi_peak = (0.88 * i16::MAX as f32) as i32;

    let mut outputs: Vec<(SoundCue, Vec<i16>)> = Vec::with_capacity(SoundCue::ALL.len());
    for cue in SoundCue::ALL {
        let pcm = synthesize_pcm(cue);
        assert!(!pcm.is_empty(), "{cue:?} 不应为空");
        assert!(
            (min_len..=max_len).contains(&pcm.len()),
            "{cue:?} 时长越界：{} samples",
            pcm.len()
        );
        // 确定性复现
        assert_eq!(pcm, synthesize_pcm(cue), "{cue:?} 应确定性可复现");

        // 峰值落在 0.65..=0.88 * i16::MAX，无削波溢出
        let peak = pcm.iter().map(|&s| (s as i32).abs()).max().unwrap_or(0);
        assert!(
            (lo_peak..=hi_peak).contains(&peak),
            "{cue:?} 峰值 {peak} 不在 [{lo_peak}, {hi_peak}] 区间"
        );

        // 有效能量（RMS）
        let sq_sum: f64 = pcm
            .iter()
            .map(|&s| {
                let f = s as f64 / i16::MAX as f64;
                f * f
            })
            .sum();
        let rms = (sq_sum / pcm.len() as f64).sqrt();
        assert!(rms > 0.02, "{cue:?} RMS 能量过低：{rms}");

        // 起止接近 0，避免爆音（click）
        let first = (pcm[0] as i32).abs();
        let last = (*pcm.last().unwrap() as i32).abs();
        assert!(
            first <= 32 && last <= 32,
            "{cue:?} 起止未归零：first={first} last={last}"
        );

        outputs.push((cue, pcm));
    }

    // 全部 13 种音色互不相同
    for i in 0..outputs.len() {
        for j in (i + 1)..outputs.len() {
            assert_ne!(
                outputs[i].1, outputs[j].1,
                "{:?} 与 {:?} 波形不应完全相同",
                outputs[i].0, outputs[j].0
            );
        }
    }
}

#[test]
fn all_four_mood_vocals_meet_acoustic_health_and_wav_contract() {
    let min_len = (SAMPLE_RATE as usize * 80) / 1000;
    let max_len = (SAMPLE_RATE as usize * 600) / 1000;
    let hi_peak = (0.88 * i16::MAX as f32).round() as i32;

    let mut outputs: Vec<(MoodVocalKind, Vec<i16>)> = Vec::with_capacity(MoodVocalKind::ALL.len());
    for kind in MoodVocalKind::ALL {
        let pcm = synth_mood_vocal_pcm(kind, 1.0);
        assert!(
            (min_len..=max_len).contains(&pcm.len()),
            "{kind:?} 时长越界"
        );
        assert_eq!(
            pcm,
            synth_mood_vocal_pcm(kind, 1.0),
            "{kind:?} 应确定性复现"
        );

        let peak = pcm.iter().map(|&s| i32::from(s).abs()).max().unwrap_or(0);
        assert!(peak > 5_000, "{kind:?} 峰值过低：{peak}");
        assert!(peak <= hi_peak, "{kind:?} 峰值超出安全限幅：{peak}");
        assert_eq!(pcm[0], 0, "{kind:?} 首样本应归零防爆音");
        assert_eq!(*pcm.last().unwrap(), 0, "{kind:?} 尾样本应归零防爆音");

        // volume = 0.0 / 负值 / NaN 必须严格全静音，但 WAV 头仍合法。
        for silent_vol in [0.0f32, -0.5, f32::NAN] {
            let silent = synth_mood_vocal_pcm(kind, silent_vol);
            assert_eq!(silent.len(), pcm.len());
            assert!(silent.iter().all(|&s| s == 0), "{kind:?} 静音档必须全零");
        }

        // RIFF/WAVE 头与长度严格一致。
        let wav = synth_mood_vocal_wav(kind, 0.75);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");
        let data_size = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
        assert_eq!(data_size, pcm.len() * 2);
        assert_eq!(wav.len(), 44 + data_size);

        outputs.push((kind, pcm));
    }

    // 4 款情绪声谱互不相同。
    for i in 0..outputs.len() {
        for j in (i + 1)..outputs.len() {
            assert_ne!(
                outputs[i].1, outputs[j].1,
                "{:?} 与 {:?} 波形不应相同",
                outputs[i].0, outputs[j].0
            );
        }
    }
}
