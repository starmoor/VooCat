//! 轻柔 Foley 拟物音与提醒风铃合成（触键、纸箱摩擦、铭牌刻字/退格与双音风铃）。

use std::f32::consts::TAU;

use super::dsp::{BandPass, OnePoleLp, Rng, SR, finalize_pcm, lerp, ms_to_samples, soft_env};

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
