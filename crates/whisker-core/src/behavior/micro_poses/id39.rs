//! ID-39 轻细节微动作（`TailWrap`/`NoseLick`/`BackRipple`/`LoafTuck`/`WhiskerSplay`/`ChirpChatter`/`CheekRub`/`TailTipFlick`/`EarSwivel`）的姿态叠加曲线。

use std::f32::consts::{PI, TAU};

use crate::pose::Pose;

use super::{
    super::micro::{ActiveMicro, MicroId},
    fin, hold_progress, lerp, smoothstep01,
};

pub(super) fn apply(active: ActiveMicro, w: f32, pose: &mut Pose) {
    match active.id {
        // 坐姿卷尾收爪：从容贴身卷尾、短暂停留微翘尾尖再舒展，3 种自然放松变体。
        MicroId::TailWrap => {
            let wrap = smoothstep01(w);
            let hold_p = hold_progress(active);
            let (lift_deg, wag_deg, squash_d, arch_d, ear_relax, head_dy_d, head_tilt_d) =
                match active.variant % 3 {
                    0 => (
                        -16.0f32, -24.0f32, -0.04f32, 0.08f32, 2.0f32, 0.0f32, 0.0f32,
                    ),
                    1 => {
                        let tap = hold_p
                            .map_or(0.0, |p| (p * TAU * 2.0).sin().max(0.0) * (1.0 - 0.35 * p));
                        (
                            -14.0 + 4.5 * tap,
                            -22.0 + 6.5 * tap,
                            -0.03,
                            0.06,
                            1.5,
                            0.0,
                            0.0,
                        )
                    }
                    _ => (-15.0, -20.0, -0.04, 0.07, 2.8, 1.6, 2.2),
                };
            pose.tail_lift = fin(pose.tail_lift, 0.0) + lift_deg * wrap;
            pose.tail_wag = fin(pose.tail_wag, 0.0) + wag_deg * wrap;
            pose.body_squash = fin(pose.body_squash, 1.0) + squash_d * wrap;
            pose.spine_arch = fin(pose.spine_arch, 0.0) + arch_d * wrap;
            pose.ear_l = fin(pose.ear_l, 0.0) - ear_relax * wrap;
            pose.ear_r = fin(pose.ear_r, 0.0) + ear_relax * wrap;
            if head_dy_d != 0.0 || head_tilt_d != 0.0 {
                pose.head_dy = fin(pose.head_dy, 0.0) + head_dy_d * wrap;
                pose.head_tilt = fin(pose.head_tilt, 0.0) + head_tilt_d * wrap;
            }
        }
        // 轻舔鼻头：tongue_out 短促探出再收回，伴轻微低头/歪头、短促微眯眼与耳尖轻动（3 种克制变体）。
        MicroId::NoseLick => {
            let env_s = smoothstep01(w);
            let hold_p = hold_progress(active);
            let (tongue_wave, head_dy_d, head_tilt_d, ear_d, squint_cap) = match active.variant % 3
            {
                0 => {
                    let flick = hold_p.map_or(0.0, |p| (p * PI).sin());
                    (0.14 + 0.42 * flick, 1.2f32, 2.0f32, 2.0f32, 0.80f32)
                }
                1 => {
                    let flick = hold_p.map_or(0.0, |p| 0.5 - 0.5 * (p * TAU * 2.0).cos());
                    (0.10 + 0.42 * flick, 1.5, -2.4, 2.6, 0.78)
                }
                _ => {
                    let p = hold_p.unwrap_or(0.0);
                    let flick = hold_p.map_or(0.0, |q| (q * PI).sin());
                    (0.12 + 0.36 * flick, 0.8 - 1.2 * p, 1.4, 1.8, 0.84)
                }
            };
            let base_tongue = fin(pose.tongue_out, 0.0).clamp(0.0, 1.0);
            let target_tongue = (tongue_wave * env_s).clamp(0.0, 0.72);
            pose.tongue_out = base_tongue.max(target_tongue).clamp(0.0, 1.0);
            pose.head_dy = fin(pose.head_dy, 0.0) + head_dy_d * env_s;
            pose.head_tilt = fin(pose.head_tilt, 0.0) + head_tilt_d * env_s;
            pose.ear_l = fin(pose.ear_l, 0.0) - ear_d * env_s;
            pose.ear_r = fin(pose.ear_r, 0.0) + ear_d * env_s;
            let base_open = fin(pose.eye_open, 1.0).clamp(0.0, 1.0);
            pose.eye_open = lerp(base_open, base_open.min(squint_cap), env_s);
        }
        // 背毛轻颤/皮肌微抖：静坐或观望时背部皮肌短促高频轻颤，克制 fur_puff 与 spine_arch 脉冲，伴耳尖轻折与尾尖微抖。
        MicroId::BackRipple => {
            let env_s = smoothstep01(w);
            let hold_p = hold_progress(active);
            let (spine_d, puff_d, ear_d, tail_d) = match active.variant % 3 {
                0 => {
                    let ripple =
                        hold_p.map_or(0.0, |p| (p * TAU * 2.5).sin().abs() * (1.0 - 0.35 * p));
                    let tail =
                        hold_p.map_or(0.0, |p| (p * TAU * 3.0).sin() * 5.5 * (1.0 - 0.3 * p));
                    (
                        0.04 + 0.08 * ripple,
                        0.05 + 0.13 * ripple,
                        1.5 + 4.5 * ripple,
                        tail,
                    )
                }
                1 => {
                    let ripple =
                        hold_p.map_or(0.0, |p| (p * TAU * 3.5).sin().abs() * (1.0 - 0.40 * p));
                    let tail =
                        hold_p.map_or(0.0, |p| (p * TAU * 3.5).sin() * 6.5 * (1.0 - 0.35 * p));
                    (
                        0.03 + 0.09 * ripple,
                        0.04 + 0.14 * ripple,
                        1.8 + 5.5 * ripple,
                        tail,
                    )
                }
                _ => {
                    let ripple =
                        hold_p.map_or(0.0, |p| (p * TAU * 2.0).sin().abs() * (1.0 - 0.30 * p));
                    let tail =
                        hold_p.map_or(0.0, |p| (p * TAU * 2.5).sin() * 4.5 * (1.0 - 0.3 * p));
                    (
                        0.05 + 0.07 * ripple,
                        0.04 + 0.11 * ripple,
                        1.2 + 3.5 * ripple,
                        tail,
                    )
                }
            };
            pose.spine_arch = fin(pose.spine_arch, 0.0) + spine_d * env_s;
            let base_puff = fin(pose.fur_puff, 0.0).clamp(0.0, 1.0);
            pose.fur_puff = (base_puff + puff_d * env_s).clamp(0.0, 1.0);
            pose.ear_l = fin(pose.ear_l, 0.0) - ear_d * env_s;
            pose.ear_r = fin(pose.ear_r, 0.0) + ear_d * env_s;
            pose.tail_wag = fin(pose.tail_wag, 0.0) + tail_d * env_s;
        }
        // 揣手收爪：双前爪往胸前轻收聚拢、身躯略微压低放松、双耳微舒，3 种自然舒适变体。
        MicroId::LoafTuck => {
            let tuck = smoothstep01(w);
            let settle = hold_progress(active).map_or(0.0, |p| (p * PI).sin());
            let (dx0, dx1, lift0, lift1, squash_d, dy_d, arch_d, ear_d) = match active.variant % 3 {
                0 => (
                    -4.0f32, -3.8f32, 2.6f32, 2.4f32, -0.07f32, 2.2f32, 0.09f32, 2.4f32,
                ),
                1 => (
                    -4.4,
                    -3.4,
                    3.0,
                    2.2,
                    -(0.06 + 0.02 * settle),
                    2.0 + 0.6 * settle,
                    0.08 + 0.02 * settle,
                    2.8,
                ),
                _ => (-3.6, -4.2, 2.4, 2.8, -0.08, 2.6, 0.11, 3.2),
            };
            pose.leg_dx[0] = fin(pose.leg_dx[0], 0.0) + dx0 * tuck;
            pose.leg_dx[1] = fin(pose.leg_dx[1], 0.0) + dx1 * tuck;
            pose.leg_lift[0] = (fin(pose.leg_lift[0], 0.0) + lift0 * tuck).max(0.0);
            pose.leg_lift[1] = (fin(pose.leg_lift[1], 0.0) + lift1 * tuck).max(0.0);
            pose.paw_lift[0] = (fin(pose.paw_lift[0], 0.0) + lift0 * tuck).max(0.0);
            pose.paw_lift[1] = (fin(pose.paw_lift[1], 0.0) + lift1 * tuck).max(0.0);
            let base_spread = fin(pose.paw_spread, 0.0).clamp(0.0, 1.0);
            pose.paw_spread = lerp(base_spread, 0.0, tuck).clamp(0.0, 1.0);
            pose.body_squash = (fin(pose.body_squash, 1.0) + squash_d * tuck).max(0.65);
            pose.body_dy = fin(pose.body_dy, 0.0) + dy_d * tuck;
            pose.spine_arch = fin(pose.spine_arch, 0.0) + arch_d * tuck;
            pose.ear_l = fin(pose.ear_l, 0.0) - ear_d * tuck;
            pose.ear_r = fin(pose.ear_r, 0.0) + ear_d * tuck;
        }
        // 探嗅张须/好奇前探：头颈轻前探微嗅、双耳前转聚焦、眼神微眯专注（3 种 smoothstep 变体）。
        MicroId::WhiskerSplay => {
            let splay = smoothstep01(w);
            let sniff = hold_progress(active).map_or(0.0, |p| (p * TAU * 2.0).sin());
            let (hdx, hdy, tilt, neck, el, er, pup, brow, eye_cap) = match active.variant % 3 {
                0 => (
                    2.8f32 + 0.6 * sniff.abs(),
                    -1.0f32 - 0.7 * sniff,
                    2.2f32,
                    0.12f32,
                    5.5f32,
                    -5.5f32,
                    0.10f32,
                    -0.14f32,
                    0.90f32,
                ),
                1 => (
                    2.2,
                    -1.8 - 0.6 * sniff,
                    -3.2,
                    0.14,
                    6.5,
                    -5.0,
                    0.12,
                    -0.18,
                    0.88,
                ),
                _ => (
                    3.2,
                    0.6 - 0.5 * sniff,
                    3.0,
                    0.11,
                    4.8,
                    -6.0,
                    0.09,
                    -0.12,
                    0.86,
                ),
            };
            pose.head_dx = fin(pose.head_dx, 0.0) + hdx * splay;
            pose.head_dy = fin(pose.head_dy, 0.0) + hdy * splay;
            pose.head_tilt = fin(pose.head_tilt, 0.0) + tilt * splay;
            pose.neck_stretch = (fin(pose.neck_stretch, 0.0) + neck * splay).clamp(0.0, 1.0);
            pose.ear_l = fin(pose.ear_l, 0.0) + el * splay;
            pose.ear_r = fin(pose.ear_r, 0.0) + er * splay;
            pose.pupil_scale = (fin(pose.pupil_scale, 1.0) + pup * splay).clamp(0.5, 1.36);
            pose.brow_press = (fin(pose.brow_press, 0.0) + brow * splay).clamp(-1.0, 1.0);
            let base_open = fin(pose.eye_open, 1.0).clamp(0.0, 1.0);
            pose.eye_open = lerp(base_open, base_open.min(eye_cap), splay);
        }
        // 看鸟咔哒/颤颚低鸣：仰头盯窗微颤、双耳紧前竖、瞳孔凝视聚焦与短促咔哒开合（3 种 smoothstep 变体）。
        MicroId::ChirpChatter => {
            let env_s = smoothstep01(w);
            let hold_p = hold_progress(active);
            let (cycles, hdx, hdy_base, tilt, neck, el, er, pup, brow, jaw_amp) =
                match active.variant % 3 {
                    0 => (
                        3.5f32, 1.8f32, -2.6f32, -2.4f32, 0.14f32, 7.2f32, -7.2f32, 0.18f32,
                        -0.18f32, 0.24f32,
                    ),
                    1 => (4.5, 1.4, -3.2, 2.8, 0.16, 7.8, -6.6, 0.20, -0.20, 0.26),
                    _ => (3.0, 2.2, -2.2, -3.4, 0.12, 6.6, -7.6, 0.16, -0.16, 0.22),
                };
            let chatter = hold_p.map_or(0.0, |p| (p * TAU * cycles).sin().abs() * (1.0 - 0.25 * p));
            pose.head_dx = fin(pose.head_dx, 0.0) + (hdx + 0.35 * chatter) * env_s;
            pose.head_dy = fin(pose.head_dy, 0.0) + (hdy_base - 0.85 * chatter) * env_s;
            pose.head_tilt = fin(pose.head_tilt, 0.0) + (tilt + 0.8 * chatter) * env_s;
            pose.neck_stretch = (fin(pose.neck_stretch, 0.0) + neck * env_s).clamp(0.0, 1.0);
            pose.ear_l = fin(pose.ear_l, 0.0) + el * env_s;
            pose.ear_r = fin(pose.ear_r, 0.0) + er * env_s;
            pose.pupil_scale = (fin(pose.pupil_scale, 1.0) + pup * env_s).clamp(0.5, 1.36);
            pose.brow_press = (fin(pose.brow_press, 0.0) + brow * env_s).clamp(-1.0, 1.0);
            let base_mouth = fin(pose.mouth_open, 0.0).clamp(0.0, 1.0);
            let target_mouth = ((0.06 + jaw_amp * chatter) * env_s).clamp(0.0, 0.40);
            pose.mouth_open = base_mouth.max(target_mouth).clamp(0.0, 1.0);
        }
        // 蹭颊：满足亲近时轻歪头侧移微低头、惬意眯眼与双耳微舒，hold 段做克制平滑往复轻蹭（3 种变体）。
        MicroId::CheekRub => {
            let env_s = smoothstep01(w);
            let (side, cycles, hdx, hdy, tilt, el, er, eye_cap) = match active.variant % 3 {
                0 => (
                    1.0f32, 1.5f32, 2.6f32, 2.0f32, 7.5f32, -3.8f32, 5.2f32, 0.28f32,
                ),
                1 => (-1.0, 1.5, -2.6, 2.1, -7.8, -5.2, 3.8, 0.26),
                _ => (1.0, 2.0, 2.9, 2.4, 8.4, -4.2, 5.6, 0.24),
            };
            let rub =
                hold_progress(active).map_or(0.0, |p| (p * TAU * cycles).sin() * (p * PI).sin());
            pose.head_dx = fin(pose.head_dx, 0.0) + (hdx + side * 0.9 * rub) * env_s;
            pose.head_dy = fin(pose.head_dy, 0.0) + (hdy - 0.55 * rub) * env_s;
            pose.head_tilt = fin(pose.head_tilt, 0.0) + (tilt + side * 2.2 * rub) * env_s;
            pose.ear_l = fin(pose.ear_l, 0.0) + el * env_s;
            pose.ear_r = fin(pose.ear_r, 0.0) + er * env_s;
            let base_open = fin(pose.eye_open, 1.0).clamp(0.0, 1.0);
            pose.eye_open = lerp(base_open, base_open.min(eye_cap), env_s);
        }
        // 尾尖轻勾：静坐或观察时尾尖克制轻提轻勾、短暂微停或二次轻抖再慢回落（仅改 TAIL 通道，3 种左右/幅度变体）。
        MicroId::TailTipFlick => {
            let env_s = smoothstep01(w);
            let hold_p = hold_progress(active);
            let win = hold_p.map_or(0.0, |p| (p * PI).sin());
            let (wag_deg, lift_deg) = match active.variant % 3 {
                0 => (11.5f32 + 4.5 * win, 4.5f32 + 2.0 * win),
                1 => (-(12.5 + 5.0 * win), 5.0 + 2.2 * win),
                _ => {
                    let bounce = hold_p.map_or(0.0, |p| {
                        (p * TAU * 1.5).sin().abs() * (1.0 - 0.35 * p) * win
                    });
                    (9.0 + 6.0 * bounce, 3.8 + 2.6 * bounce)
                }
            };
            pose.tail_lift = fin(pose.tail_lift, 0.0) + lift_deg * env_s;
            pose.tail_wag = fin(pose.tail_wag, 0.0) + wag_deg * env_s;
        }
        // 听声转耳/雷达耳：单耳或双耳交替外转定向寻声，伴随克制轻微转头（仅改 EARS|HEAD 通道，3 种变体）。
        MicroId::EarSwivel => {
            let env_s = smoothstep01(w);
            let hold_p = hold_progress(active);
            let win = hold_p.map_or(0.0, |p| (p * PI).sin());
            let (el_deg, er_deg, tilt_deg, hdx) = match active.variant % 3 {
                0 => (
                    -(14.0f32 + 4.0 * win),
                    2.4f32,
                    -(3.0f32 + 0.8 * win),
                    -1.1f32,
                ),
                1 => (-2.4, 14.5 + 4.0 * win, 3.2 + 0.8 * win, 1.1),
                _ => {
                    let alt = hold_p.map_or(0.0, |p| (p * TAU).sin());
                    let left_scan = alt.max(0.0);
                    let right_scan = (-alt).max(0.0);
                    (
                        -(10.0 + 7.5 * left_scan),
                        10.0 + 7.5 * right_scan,
                        -2.8 * alt,
                        -0.9 * alt,
                    )
                }
            };
            pose.ear_l = fin(pose.ear_l, 0.0) + el_deg * env_s;
            pose.ear_r = fin(pose.ear_r, 0.0) + er_deg * env_s;
            pose.head_tilt = fin(pose.head_tilt, 0.0) + tilt_deg * env_s;
            pose.head_dx = fin(pose.head_dx, 0.0) + hdx * env_s;
        }
        _ => {}
    }
}
