//! 轻柔 Foley 拟物音、提醒风铃与多情绪拟猫声谱预设（ID-89：打招呼颤音、撒娇咕噜、委屈短哼、逗猫咔哒双连音）。

use std::f32::consts::{PI, TAU};

use super::{
    SAMPLE_RATE,
    dsp::{
        BandPass, OnePoleLp, Rng, SR, finalize_pcm, finalize_pcm_scaled, lerp, ms_to_samples,
        pcm_to_wav_bytes, soft_env,
    },
};

/// 多情绪拟猫声谱预设（ID-89，纯程序化 DSP 合成，零外部资源）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MoodVocalKind {
    /// 打招呼颤音：轻快上扬短促颤音「唔噜～」，适合开机问候或重逢。
    GreetingTrill,
    /// 撒娇咕噜：偏暖、呼吸感柔和的低频周期调制咕噜短段。
    AffectionPurr,
    /// 委屈短哼：轻柔微降调的短促软哼，克制不刺耳。
    SoftWhimper,
    /// 看鸟/逗猫咔哒：轻快短脉冲双连音，生动俏皮。
    PlayfulChirp,
}

impl MoodVocalKind {
    /// 全部多情绪拟猫声谱预设清单。
    pub const ALL: [Self; 4] = [
        Self::GreetingTrill,
        Self::AffectionPurr,
        Self::SoftWhimper,
        Self::PlayfulChirp,
    ];
}

/// 合成指定情绪声谱的单声道 16-bit PCM 样本（`volume` 自动钳位到 `0.0..=1.0`，非有限值或 `<= 0.0` 输出全静音）。
pub fn synth_mood_vocal_pcm(kind: MoodVocalKind, volume: f32) -> Vec<i16> {
    match kind {
        MoodVocalKind::GreetingTrill => synth_greeting_trill(volume),
        MoodVocalKind::AffectionPurr => synth_affection_purr(volume),
        MoodVocalKind::SoftWhimper => synth_soft_whimper(volume),
        MoodVocalKind::PlayfulChirp => synth_playful_chirp(volume),
    }
}

/// 合成指定情绪声谱的合法 RIFF/WAVE 字节流（`volume` 自动钳位到 `0.0..=1.0`）。
pub fn synth_mood_vocal_wav(kind: MoodVocalKind, volume: f32) -> Vec<u8> {
    let pcm = synth_mood_vocal_pcm(kind, volume);
    pcm_to_wav_bytes(&pcm, SAMPLE_RATE)
}

fn synth_greeting_trill(volume: f32) -> Vec<i16> {
    let n = ms_to_samples(240);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1089_0001);
    let mut bp = BandPass::new(1120.0, 2.0);
    let mut breath_lp = OnePoleLp::new(1500.0);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let t = i as f32 / SR;
        let u = i as f32 / n as f32;
        let pitch = lerp(460.0, 820.0, u * u * (3.0 - 2.0 * u));
        phase += TAU * pitch / SR;
        let trill = 0.62 + 0.38 * (TAU * 28.0 * t).sin();
        let voice = phase.sin() + 0.32 * (2.0 * phase).sin() + 0.12 * (3.0 * phase).sin();
        bp.tune(lerp(920.0, 1480.0, (u * PI).sin()), 2.0);
        let formant = bp.process(voice) * 0.72;
        let breath = breath_lp.process(rng.next_bipolar()) * 0.06;
        *out = (voice * 0.42 + formant + breath) * trill * soft_env(u, 0.12, 0.26);
    }
    finalize_pcm_scaled(&mut buf, 0.76, volume)
}

fn synth_affection_purr(volume: f32) -> Vec<i16> {
    let n = ms_to_samples(480);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1089_0002);
    let mut lp1 = OnePoleLp::new(230.0);
    let mut lp2 = OnePoleLp::new(170.0);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let t = i as f32 / SR;
        let u = i as f32 / n as f32;
        phase += TAU * 50.0 / SR;
        let breathe = 0.68 + 0.32 * (TAU * 0.9 * t).sin();
        let pulse = 0.44 + 0.56 * (0.5 + 0.5 * (TAU * 24.0 * t).sin()).powf(1.35);
        let tone = phase.sin() * 0.52 + (2.0 * phase).sin() * 0.20;
        let rumble = lp2.process(lp1.process(rng.next_bipolar())) * 1.35;
        *out = (tone + rumble) * pulse * breathe * soft_env(u, 0.16, 0.24);
    }
    finalize_pcm_scaled(&mut buf, 0.70, volume)
}

fn synth_soft_whimper(volume: f32) -> Vec<i16> {
    let n = ms_to_samples(210);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1089_0003);
    let mut lp = OnePoleLp::new(1180.0);
    let mut breath_lp = OnePoleLp::new(980.0);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let pitch = lerp(610.0, 365.0, u.powf(0.85));
        let wobble = 1.0 + 0.015 * (u * TAU * 3.0).sin();
        phase += TAU * pitch * wobble / SR;
        let core = phase.sin() * 0.78 + (2.0 * phase).sin() * 0.16;
        let soft = lp.process(core);
        let air = breath_lp.process(rng.next_bipolar()) * 0.12 * (u * PI).sin();
        *out = (soft + air) * soft_env(u, 0.18, 0.34);
    }
    finalize_pcm_scaled(&mut buf, 0.68, volume)
}

fn synth_playful_chirp(volume: f32) -> Vec<i16> {
    let n = ms_to_samples(260);
    let mut buf = vec![0.0f32; n];
    let mut rng = Rng::new(0x1089_0004);
    let mut bp = BandPass::new(1850.0, 2.2);
    let mut phase = 0.0f32;

    for (i, out) in buf.iter_mut().enumerate() {
        let u = i as f32 / n as f32;
        let seg = if (0.02..0.40).contains(&u) {
            Some(((u - 0.02) / 0.38, 0.0f32))
        } else if (0.54..0.94).contains(&u) {
            Some(((u - 0.54) / 0.40, 1.0f32))
        } else {
            None
        };
        let Some((k, second)) = seg else {
            *out = 0.0;
            continue;
        };
        let f0 = lerp(680.0, 760.0, second);
        let f1 = lerp(980.0, 1080.0, second);
        phase += TAU * lerp(f0, f1, k.sqrt()) / SR;
        let trill = 0.74 + 0.26 * (k * TAU * 4.5).sin();
        let tone = (phase.sin() * 0.76 + (2.0 * phase).sin() * 0.22) * trill;
        let click = bp.process(rng.next_bipolar()) * 0.38 * (-k * 8.0).exp();
        *out = (tone + click) * soft_env(k, 0.10, 0.28);
    }
    finalize_pcm_scaled(&mut buf, 0.74, volume)
}

/// 9. 极轻肉垫跟打/触键声（36ms）：短阻尼木质微击，音量克制不吵。
pub(super) fn synth_key_tap() -> Vec<i16> {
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
pub(super) fn synth_box_rustle() -> Vec<i16> {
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
pub(super) fn synth_engrave_tick() -> Vec<i16> {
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
pub(super) fn synth_erase_tick() -> Vec<i16> {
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
pub(super) fn synth_chime() -> Vec<i16> {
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
