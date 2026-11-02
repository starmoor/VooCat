//! 跨平台程序化音频合成器（22050Hz 16-bit 单声道 PCM，零外部依赖）。
//! 为全部 13 种 `SoundCue` 合成克制、温暖、治愈的桌宠拟猫声与轻柔 Foley，供 Windows / macOS 平台后端共用。
//! 子模块导航：轻量滤波器、噪声源与去爆音归一化见 `sound/dsp.rs`。

use std::f32::consts::{PI, TAU};

use whisker_core::sound::SoundCue;

mod dsp;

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

/// 9. 极轻肉垫跟打/触键声（36ms）：短阻尼木质微击，音量克制不吵。
fn synth_key_tap() -> Vec<i16> {
    let n = ms_to_samples(36);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1009_0009);
    let mut lp = OnePoleLp::new(1900.0);
    let mut p1 = 0.0f32;
    let mut p2 = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        p1 += TAU * 1320.0 / SR;
        p2 += TAU * 2380.0 / SR;
        let click = (p1.sin() * 0.65 + p2.sin() * 0.35) * (-u * 7.5).exp();
        let felt = lp.process(rng.next_bipolar()) * 0.28 * (-u * 12.0).exp();
        *out = (click + felt) * soft_env(u, 0.16, 0.30);
    }
    finalize_pcm(&mut buf, 0.68)
}

/// 10. 开箱瓦楞纸箱沙沙摩擦声（210ms）：双段带通调制柔噪。
fn synth_box_rustle() -> Vec<i16> {
    let n = ms_to_samples(210);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x100A_000A);
    let mut bp_lo = BandPass::new(680.0, 1.3);
    let mut bp_hi = BandPass::new(1680.0, 1.8);

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let noise = rng.next_bipolar();
        // 两小波沙沙起伏，模拟纸板折页摩擦
        let swell = 0.55 + 0.45 * (u * TAU * 2.0 - 0.6).sin();
        let rustle = bp_lo.process(noise) * 0.65 + bp_hi.process(noise) * 0.55;
        let env = soft_env(u, 0.14, 0.28);
        *out = rustle * swell * env;
    }
    finalize_pcm(&mut buf, 0.74)
}

/// 11. 铭牌刻字清脆轻叮/小凿声（68ms）：清亮黄铜泛音短衰减 + 微弱落刀瞬态。
fn synth_engrave_tick() -> Vec<i16> {
    let n = ms_to_samples(68);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x100B_000B);
    let mut bp = BandPass::new(3100.0, 2.0);
    let mut p1 = 0.0f32;
    let mut p2 = 0.0f32;
    let mut p3 = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        p1 += TAU * 1760.0 / SR;
        p2 += TAU * 2640.0 / SR;
        p3 += TAU * 4186.0 / SR;
        let chime = p1.sin() * 0.62 * (-u * 4.5).exp()
            + p2.sin() * 0.30 * (-u * 6.5).exp()
            + p3.sin() * 0.14 * (-u * 9.0).exp();
        let chisel = bp.process(rng.next_bipolar()) * 0.32 * (-u * 14.0).exp();
        *out = (chime + chisel) * soft_env(u, 0.09, 0.25);
    }
    finalize_pcm(&mut buf, 0.76)
}

/// 12. 铭牌退格轻刮擦声（68ms）：柔和反向微扫频 + 短金属屑摩擦。
fn synth_erase_tick() -> Vec<i16> {
    let n = ms_to_samples(68);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x100C_000C);
    let mut bp = BandPass::new(2350.0, 1.8);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let pitch = lerp(1920.0, 1120.0, u);
        phase += TAU * pitch / SR;
        let sweep = phase.sin() * 0.42 * (-u * 5.0).exp();
        let scrape = bp.process(rng.next_bipolar()) * 0.78 * soft_env(u, 0.12, 0.40);
        *out = (sweep + scrape) * soft_env(u, 0.10, 0.28);
    }
    finalize_pcm(&mut buf, 0.72)
}

/// 13. 提醒/完成轻柔风铃双音（320ms）：C6 → G6 柔和五度正弦泛音长余韵。
fn synth_chime() -> Vec<i16> {
    let n = ms_to_samples(320);
    let mut buf = vec![0.0f32; n];
    let split = ms_to_samples(88);
    let mut p1 = 0.0f32;
    let mut p2 = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u1 = i as f32 / n as f32;
        p1 += TAU * 1046.5 / SR; // C6
        let note1 = (p1.sin() * 0.75 + (2.0 * p1).sin() * 0.16)
            * (-u1 * 4.2).exp()
            * soft_env(u1, 0.03, 0.15);

        let note2 = if i >= split {
            let u2 = (i - split) as f32 / (n - split) as f32;
            p2 += TAU * 1567.98 / SR; // G6
            (p2.sin() * 0.78 + (2.0 * p2).sin() * 0.18)
                * (-u2 * 3.8).exp()
                * soft_env(u2, 0.04, 0.22)
        } else {
            0.0
        };
        *out = note1 + note2;
    }
    finalize_pcm(&mut buf, 0.82)
}

#[cfg(test)]
mod tests {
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
}
