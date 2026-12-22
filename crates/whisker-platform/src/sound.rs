//! 跨平台程序化音频合成器（22050Hz 16-bit 单声道 PCM，零外部依赖）。
//! 为全部 15 种 `SoundCue` 合成克制、温暖、治愈的桌宠拟猫声与轻柔 Foley，供 Windows / macOS 平台后端共用。
//! 子模块导航：轻量滤波器、噪声源与去爆音归一化见 `sound/dsp.rs`；轻柔 Foley、提醒风铃与多情绪拟猫声谱预设见 `sound/foley.rs`；纯程序化伴随环境音合成见 `sound/ambient.rs`；跨平台伴随环境音循环播放器见 `sound/ambient_player.rs`。

use std::f32::consts::{PI, TAU};

use whisker_core::sound::SoundCue;

pub mod ambient;
pub mod ambient_player;
mod dsp;
mod foley;

pub use ambient::{
    AmbientLoop, AmbientSoundKind, synthesize_ambient_loop, synthesize_ambient_loop_with_volume,
};
pub use ambient_player::{
    AmbientPlayer, AmbientPlayerEvent, RecordingAmbientPlayer, SystemAmbientPlayer,
};
pub use foley::{MoodVocalKind, synth_mood_vocal_pcm, synth_mood_vocal_wav};

use foley::{synth_box_rustle, synth_chime, synth_engrave_tick, synth_erase_tick, synth_key_tap};

use dsp::{BandPass, OnePoleLp, Rng, SR, finalize_pcm, lerp, ms_to_samples, soft_env};

/// 统一采样率（Hz）：兼顾柔和人耳频段与低内存占用。
pub const SAMPLE_RATE: u32 = 22_050;

/// 为指定语义音效合成单声道 16-bit PCM 样本（确定性可复现、无爆音、无削波）。
pub fn synthesize_pcm(cue: SoundCue) -> Vec<i16> {
    match cue {
        SoundCue::Meow => synth_meow(),
        SoundCue::Purr => synth_purr(),
        SoundCue::Chirp => synth_chirp(),
        SoundCue::Jump => synth_jump(),
        SoundCue::Land => synth_land(),
        SoundCue::Pounce => synth_pounce(),
        SoundCue::Sneeze => synth_sneeze(),
        SoundCue::Yawn => synth_yawn(),
        SoundCue::KeyTap => synth_key_tap(),
        SoundCue::BoxRustle => synth_box_rustle(),
        SoundCue::EngraveTick => synth_engrave_tick(),
        SoundCue::EraseTick => synth_erase_tick(),
        SoundCue::Chime => synth_chime(),
        SoundCue::Munch => synth_munch(),
        SoundCue::TreatMeow => synth_treat_meow(),
    }
}

/// 1. 柔和短喵（270ms）：基频平滑上扬再微降 + 双软共振峰 + 极轻气声。
fn synth_meow() -> Vec<i16> {
    let n = ms_to_samples(270);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1001_0001);
    let mut f1 = BandPass::new(980.0, 2.2);
    let mut f2 = BandPass::new(2050.0, 2.8);
    let mut breath_lp = OnePoleLp::new(1600.0);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let pitch = if u < 0.38 {
            lerp(520.0, 745.0, (u / 0.38).sqrt())
        } else {
            lerp(745.0, 555.0, (u - 0.38) / 0.62)
        };
        let vibrato = 1.0 + 0.012 * (u * TAU * 4.5).sin();
        phase += TAU * pitch * vibrato / SR;

        // 柔和声门波：基频为主，二三次谐波温和衰减
        let glottal = phase.sin() + 0.36 * (2.0 * phase).sin() + 0.14 * (3.0 * phase).sin();
        // 口腔开合共振峰滑移（"m-ia-ow"）
        f1.tune(lerp(820.0, 1180.0, (u * PI).sin()), 2.2);
        f2.tune(lerp(1750.0, 2250.0, (u * PI).sin()), 2.6);
        let formants = f1.process(glottal) * 0.85 + f2.process(glottal) * 0.35;
        let breath = breath_lp.process(rng.next_bipolar()) * 0.06;
        let env = soft_env(u, 0.14, 0.32);
        *out = (glottal * 0.35 + formants + breath) * env;
    }
    finalize_pcm(&mut buf, 0.80)
}

/// 2. 温暖低频呼噜（400ms）：26Hz 柔和脉动调制 + 低通暖噪 + 轻低频谐波。
fn synth_purr() -> Vec<i16> {
    let n = ms_to_samples(400);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1002_0002);
    let mut rumble_lp = OnePoleLp::new(260.0);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let t = i as f32 / SR;
        let u = i as f32 / n as f32;
        phase += TAU * 56.0 / SR;
        let pulse = 0.42 + 0.58 * (0.5 + 0.5 * (TAU * 26.0 * t).sin()).powf(1.4);
        let tone = phase.sin() * 0.48 + (2.0 * phase).sin() * 0.22;
        let rumble = rumble_lp.process(rng.next_bipolar()) * 0.95;
        let env = soft_env(u, 0.18, 0.24);
        *out = (tone + rumble) * pulse * env;
    }
    finalize_pcm(&mut buf, 0.72)
}

/// 3. 短促好奇「布鲁/嗯？」双音微扬（140ms）：轻颤音调制 + 上扬柔正弦。
fn synth_chirp() -> Vec<i16> {
    let n = ms_to_samples(140);
    let mut buf = vec![0.0f32; n];
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let t = i as f32 / SR;
        let u = i as f32 / n as f32;
        let pitch = lerp(490.0, 890.0, u * u * (3.0 - 2.0 * u));
        phase += TAU * pitch / SR;
        let trill = 0.68 + 0.32 * (TAU * 34.0 * t).sin();
        let sig = phase.sin() + 0.24 * (2.0 * phase).sin();
        let env = soft_env(u, 0.14, 0.28);
        *out = sig * trill * env;
    }
    finalize_pcm(&mut buf, 0.78)
}

/// 4. 轻巧起跳气声/软弹音（105ms）：上扬正弦 + 轻绒空气感。
fn synth_jump() -> Vec<i16> {
    let n = ms_to_samples(105);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1004_0004);
    let mut lp = OnePoleLp::new(1350.0);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let pitch = lerp(260.0, 620.0, u.powf(0.75));
        phase += TAU * pitch / SR;
        let boing = phase.sin() * 0.82 + (2.0 * phase).sin() * 0.12;
        let air = lp.process(rng.next_bipolar()) * 0.16 * (1.0 - u);
        let env = soft_env(u, 0.10, 0.42);
        *out = (boing + air) * env;
    }
    finalize_pcm(&mut buf, 0.74)
}

/// 5. 肉垫落地软闷拍（85ms）：低频阻尼正弦下坠 + 短低通闷噪。
fn synth_land() -> Vec<i16> {
    let n = ms_to_samples(85);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1005_0005);
    let mut lp = OnePoleLp::new(360.0);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let pitch = lerp(165.0, 64.0, u.sqrt());
        phase += TAU * pitch / SR;
        let thump = phase.sin() * (-u * 5.2).exp();
        let pad_noise = lp.process(rng.next_bipolar()) * 0.55 * (-u * 8.5).exp();
        let env = soft_env(u, 0.08, 0.35);
        *out = (thump + pad_noise) * env;
    }
    finalize_pcm(&mut buf, 0.76)
}

/// 6. 扑鼠/扑动轻快短冲音（145ms）：快跃音高弧线 + 柔和带通气浪。
fn synth_pounce() -> Vec<i16> {
    let n = ms_to_samples(145);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1006_0006);
    let mut bp = BandPass::new(1100.0, 1.4);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let pitch = if u < 0.45 {
            lerp(310.0, 740.0, u / 0.45)
        } else {
            lerp(740.0, 410.0, (u - 0.45) / 0.55)
        };
        phase += TAU * pitch / SR;
        bp.tune(lerp(850.0, 1850.0, (u * PI).sin()), 1.5);
        let whoosh = bp.process(rng.next_bipolar()) * 0.70;
        let body = phase.sin() * 0.55;
        let env = soft_env(u, 0.12, 0.36);
        *out = (body + whoosh) * env;
    }
    finalize_pcm(&mut buf, 0.78)
}

/// 7. 小猫迷你打喷嚏「阿嚏」（150ms）：微吸气前奏 + 柔和带通气噪突发与柔收尾。
fn synth_sneeze() -> Vec<i16> {
    let n = ms_to_samples(150);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1007_0007);
    let mut bp = BandPass::new(2100.0, 1.2);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let v = if u < 0.22 {
            // 迷你小吸气 "a-"
            let k = u / 0.22;
            phase += TAU * lerp(520.0, 700.0, k) / SR;
            phase.sin() * 0.22 * (k * PI).sin()
        } else {
            // 柔脆气喷 "-choo"
            let k = (u - 0.22) / 0.78;
            bp.tune(lerp(2300.0, 1050.0, k.sqrt()), 1.3);
            let burst = bp.process(rng.next_bipolar()) * (-k * 4.2).exp() * 1.15;
            phase += TAU * lerp(690.0, 320.0, k) / SR;
            let pip = phase.sin() * 0.35 * (-k * 5.8).exp();
            (burst + pip) * soft_env(k, 0.05, 0.35)
        };
        *out = v;
    }
    finalize_pcm(&mut buf, 0.78)
}

/// 8. 轻柔打哈欠下行叹息（360ms）：缓降软音 + 轻气声。
fn synth_yawn() -> Vec<i16> {
    let n = ms_to_samples(360);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1008_0008);
    let mut lp = OnePoleLp::new(1050.0);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let pitch = lerp(630.0, 330.0, u.powf(1.25));
        phase += TAU * pitch / SR;
        let voice = phase.sin() * 0.75 + (2.0 * phase).sin() * 0.16;
        let sigh = lp.process(rng.next_bipolar()) * 0.24 * (u * PI).sin();
        let env = soft_env(u, 0.22, 0.36);
        *out = (voice + sigh) * env;
    }
    finalize_pcm(&mut buf, 0.74)
}

/// 14. 零食咀嚼/吧唧双拍轻脆音（215ms）：两段短促酥脆咬合（咔嚓）+ 暖软抿嘴收尾（吧唧）。
fn synth_munch() -> Vec<i16> {
    let n = ms_to_samples(215);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x100E_000E);
    let mut bp_hi = BandPass::new(1950.0, 1.5);
    let mut bp_lo = BandPass::new(820.0, 1.4);
    let mut lip_lp = OnePoleLp::new(920.0);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let noise = rng.next_bipolar();
        // 两段短促啃咬脉冲：0.02..0.44 主咬合（咔嚓），0.50..0.94 柔和抿嘴（吧唧）。
        let bite1 = if (0.02..0.44).contains(&u) {
            let k = (u - 0.02) / 0.42;
            (-k * 5.6).exp() * soft_env(k, 0.06, 0.30)
        } else {
            0.0
        };
        let bite2 = if (0.50..0.94).contains(&u) {
            let k = (u - 0.50) / 0.44;
            (-k * 4.8).exp() * soft_env(k, 0.08, 0.34)
        } else {
            0.0
        };
        let env = bite1 + 0.82 * bite2;
        bp_hi.tune(lerp(2250.0, 1520.0, u), 1.5);
        bp_lo.tune(lerp(960.0, 680.0, u), 1.4);
        let crunch = bp_hi.process(noise) * 0.78 + bp_lo.process(noise) * 0.58;

        // 温暖抿嘴低频软音，让咀嚼感更圆润不刺耳。
        let pitch = if u < 0.48 {
            lerp(420.0, 270.0, u / 0.48)
        } else {
            lerp(390.0, 240.0, (u - 0.48) / 0.52)
        };
        phase += TAU * pitch / SR;
        let smack = lip_lp.process(phase.sin() * 0.46 + (2.0 * phase).sin() * 0.14);

        *out = (crunch + smack) * env * soft_env(u, 0.04, 0.14);
    }
    finalize_pcm(&mut buf, 0.78)
}

/// 15. 吃猫条急切「喵嗷~喵嗷~」双连撒娇叫声（420ms）：两段紧凑上扬再圆润收口的鼻音共振峰喵嗷 + 轻快颤音。
fn synth_treat_meow() -> Vec<i16> {
    let n = ms_to_samples(420);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x100F_000F);
    let mut f1 = BandPass::new(1050.0, 2.1);
    let mut f2 = BandPass::new(2150.0, 2.5);
    let mut breath_lp = OnePoleLp::new(1750.0);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let syllable = if (0.01..0.46).contains(&u) {
            Some(((u - 0.01) / 0.45, 0.0f32))
        } else if (0.53..0.98).contains(&u) {
            Some(((u - 0.53) / 0.45, 1.0f32))
        } else {
            None
        };
        let Some((k, second)) = syllable else {
            *out = 0.0;
            continue;
        };
        // 第二声略高更急切：基频快速上扬到「喵」峰，再带圆润「嗷」尾音微落。
        let base_lo = lerp(550.0, 595.0, second);
        let peak = lerp(860.0, 930.0, second);
        let tail_lo = lerp(635.0, 675.0, second);
        let pitch = if k < 0.36 {
            lerp(base_lo, peak, (k / 0.36).powf(0.75))
        } else {
            lerp(peak, tail_lo, ((k - 0.36) / 0.64).powf(1.15))
        };
        // 急切撒娇的轻快喉颤（~16Hz）
        let vibrato = 1.0 + 0.022 * (k * TAU * 3.2).sin();
        phase += TAU * pitch * vibrato / SR;

        let glottal = phase.sin()
            + 0.42 * (2.0 * phase).sin()
            + 0.18 * (3.0 * phase).sin()
            + 0.07 * (4.0 * phase).sin();
        // 口腔从 "m" 张开到 "ia-ao" 的共振峰滑移
        let open = (k * PI).sin();
        f1.tune(lerp(840.0, 1340.0, open) + second * 45.0, 2.1);
        f2.tune(lerp(1820.0, 2480.0, open) + second * 70.0, 2.5);
        let formants = f1.process(glottal) * 0.90 + f2.process(glottal) * 0.40;
        let breath = breath_lp.process(rng.next_bipolar()) * 0.07;
        let env = soft_env(k, 0.11, 0.28) * lerp(0.94, 1.0, second);
        *out = (glottal * 0.34 + formants + breath) * env;
    }
    finalize_pcm(&mut buf, 0.86)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod munch_tests {
    use super::*;

    #[test]
    fn munch_waveform_meets_crunch_profile_and_double_bite_envelope() {
        let pcm = synthesize_pcm(SoundCue::Munch);
        let expected_len = ms_to_samples(215);
        assert_eq!(pcm.len(), expected_len);
        assert_eq!(pcm, synthesize_pcm(SoundCue::Munch));

        // 首段咔嚓、中间间隙、二段吧唧三段能量应呈现「高-低-高」双拍咀嚼轮廓。
        let rms_slice = |start_ms: u32, end_ms: u32| -> f64 {
            let s = ms_to_samples(start_ms).min(pcm.len());
            let e = ms_to_samples(end_ms).min(pcm.len());
            let sum: f64 = pcm[s..e]
                .iter()
                .map(|&v| {
                    let f = v as f64 / i16::MAX as f64;
                    f * f
                })
                .sum();
            (sum / (e - s).max(1) as f64).sqrt()
        };
        let bite1_rms = rms_slice(8, 70);
        let gap_rms = rms_slice(95, 108);
        let bite2_rms = rms_slice(112, 180);
        assert!(bite1_rms > 0.05, "第一拍咀嚼能量过低：{bite1_rms}");
        assert!(bite2_rms > 0.04, "第二拍抿嘴能量过低：{bite2_rms}");
        assert!(
            gap_rms < bite1_rms * 0.35 && gap_rms < bite2_rms * 0.35,
            "两拍咀嚼之间应有清晰短停顿：bite1={bite1_rms} gap={gap_rms} bite2={bite2_rms}"
        );
    }

    #[test]
    fn treat_meow_waveform_has_double_eager_syllables() {
        let pcm = synthesize_pcm(SoundCue::TreatMeow);
        assert_eq!(pcm.len(), ms_to_samples(420));
        assert_eq!(pcm, synthesize_pcm(SoundCue::TreatMeow));

        let rms_slice = |start_ms: u32, end_ms: u32| -> f64 {
            let s = ms_to_samples(start_ms).min(pcm.len());
            let e = ms_to_samples(end_ms).min(pcm.len());
            let sum: f64 = pcm[s..e]
                .iter()
                .map(|&v| {
                    let f = v as f64 / i16::MAX as f64;
                    f * f
                })
                .sum();
            (sum / (e - s).max(1) as f64).sqrt()
        };
        let s1 = rms_slice(30, 170);
        let gap = rms_slice(196, 220);
        let s2 = rms_slice(245, 390);
        assert!(s1 > 0.08, "首声喵嗷能量过低：{s1}");
        assert!(s2 > 0.08, "次声喵嗷能量过低：{s2}");
        assert!(
            gap < 0.01,
            "两声喵嗷之间应有清晰停顿：s1={s1} gap={gap} s2={s2}"
        );
    }
}
