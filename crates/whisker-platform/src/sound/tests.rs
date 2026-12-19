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
