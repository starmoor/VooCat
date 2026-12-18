//! 轻细节组（`MicroGroup::Detail`）微动作的姿态叠加曲线（含 `BackRipple` 与 `LoafTuck` 3 种变体）。

use std::f32::consts::{PI, TAU};

use crate::pose::{Emotion, Pose};

use super::{
    super::micro::{ActiveMicro, MicroId},
    fin, hold_progress, lerp, smoothstep01,
};

pub(super) fn apply(active: ActiveMicro, w: f32, u: f32, pose: &mut Pose) {
    match active.id {
        MicroId::EarTwitch => {
            let flick = (u * PI * 4.0).sin().max(0.0) * w;
            match active.variant % 3 {
                0 => pose.ear_l -= 20.0 * flick,
                1 => pose.ear_r += 20.0 * flick,
                _ => {
                    pose.ear_l -= 17.0 * flick;
                    pose.ear_r += 17.0 * flick;
                }
            }
        }
        // 窗边低头观察/上下点头测距（坐/站均可见，不用向后拉头的 head_dip，视线统一走 gaze_override）。
        MicroId::LedgeDangle => {
            match active.variant % 3 {
                0 => {
                    // 1. 轻探身低头俯视窗缘下方
                    let sway = (u * PI * 2.0).sin();
                    pose.body_dx += 2.2 * w;
                    pose.body_tilt += 3.8 * w;
                    pose.spine_arch -= 0.10 * w;
                    pose.head_dx += 3.2 * w;
                    pose.head_dy += (3.6 + 0.8 * sway) * w;
                    pose.head_tilt += (6.5 + 1.8 * sway) * w;
                    pose.ear_l -= 5.0 * w;
                    pose.ear_r += 6.0 * w;
                    pose.tail_wag += sway * 8.0 * w;
                }
                1 => {
                    // 2. 上下点头视差测距（约 2.5 次克制起伏，贴合猫咪打量落差习性）
                    let bob = 0.5 - 0.5 * (u * TAU * 2.5).cos();
                    pose.body_dx += 2.6 * w;
                    pose.body_tilt += 4.2 * w;
                    pose.spine_arch -= 0.12 * w;
                    pose.body_squash -= 0.03 * bob * w;
                    pose.head_dx += (2.8 + 1.4 * bob) * w;
                    pose.head_dy += (1.8 + 4.4 * bob) * w;
                    pose.head_tilt += (3.5 + 4.5 * bob) * w;
                    pose.ear_l -= (6.0 + 2.0 * bob) * w;
                    pose.ear_r += (7.0 + 2.0 * bob) * w;
                    pose.pupil_scale = (pose.pupil_scale + 0.12 * w).min(1.36);
                    pose.tail_lift += 4.0 * w;
                    pose.tail_wag += (u * PI * 3.0).sin() * 5.0 * w;
                }
                _ => {
                    // 3. 谨慎歪头打量 + 尾尖平衡轻摆
                    let sway = (u * PI * 2.0).sin();
                    pose.body_dx += 1.8 * w;
                    pose.body_tilt += 3.0 * w;
                    pose.head_dx += 2.4 * w;
                    pose.head_dy += 3.0 * w;
                    pose.head_tilt += (4.0 + 6.0 * sway) * w;
                    pose.ear_l += (-4.0 + 3.0 * sway) * w;
                    pose.ear_r += (5.0 + 3.0 * sway) * w;
                    pose.tail_wag += sway * 11.0 * w;
                }
            }
            if w > 0.25 {
                pose.emotion = Emotion::Curious;
            }
        }
        MicroId::HeadTilt => match active.variant % 3 {
            0 => {
                let sway = (u * PI * 2.5).sin() * w;
                pose.head_tilt += 8.5 * w;
                pose.ear_l += 4.5 * w;
                pose.ear_r -= 2.5 * w;
                pose.tail_wag += sway * 11.0;
            }
            1 => {
                let sway = (u * PI * 3.0).sin() * w;
                pose.head_tilt -= 9.0 * w;
                pose.head_dy -= 1.2 * w;
                pose.ear_r += 4.5 * w;
                pose.ear_l -= 2.0 * w;
                pose.tail_wag += sway * 10.0;
            }
            _ => {
                let tilt = (u * PI * 2.0).sin() * w;
                let sway = (u * PI * 3.5).sin() * w;
                pose.head_tilt += tilt * 7.5;
                pose.ear_l += 3.0 * w;
                pose.tail_wag += sway * 12.0;
            }
        },
        // 慢眨眼（猫之吻）：平滑慢闭—短停—慢睁，伴随极轻颔首与双耳放松外展。
        MicroId::SlowBlink => {
            let close = smoothstep01(w);
            let base_open = fin(pose.eye_open, 1.0).clamp(0.0, 1.0);
            pose.eye_open = lerp(base_open, 0.0, close);
            let tilt_dir = match active.variant % 3 {
                0 => 1.0,
                1 => -1.0,
                _ => 0.0,
            };
            pose.head_dy += 1.2 * close;
            pose.head_tilt += 1.5 * tilt_dir * close;
            pose.ear_l -= 3.0 * close;
            pose.ear_r += 3.0 * close;
        }
        // 轻甩单爪：抬起单侧前爪在 hold 段做 2.5–3 次干脆利落的衰减轻抖，伴随微低头瞄爪与轻微重心后移。
        MicroId::PawShake => {
            let lift_env = smoothstep01(w);
            let paw = (active.variant & 1) as usize;
            let side = if paw == 0 { 1.0f32 } else { -1.0f32 };
            let flick = hold_progress(active).map_or(0.0, |p| {
                let damp = 1.0 - 0.55 * p;
                let cycles = if active.variant % 4 < 2 { 2.5 } else { 3.0 };
                (p * TAU * cycles).sin() * damp
            });
            let lift_delta = ((7.5 + 3.2 * flick.abs()) * lift_env).max(0.0);
            let dx_delta = (3.2 + 4.4 * flick) * lift_env;
            // 坐姿由 paw_lift 驱动、站姿由 leg_lift/leg_dx 驱动，二者在 ik.rs 互斥读取，不重复叠加。
            pose.paw_lift[paw] += lift_delta;
            pose.leg_lift[paw] += lift_delta;
            pose.leg_dx[paw] += dx_delta;
            let base_spread = fin(pose.paw_spread, 0.0).clamp(0.0, 1.0);
            pose.paw_spread =
                (base_spread + (0.35 * flick.abs() + 0.08) * lift_env).clamp(0.0, 1.0);
            pose.body_dx -= 1.2 * lift_env;
            pose.body_tilt -= 2.2 * lift_env;
            pose.head_dx += 1.4 * lift_env;
            pose.head_dy += 2.2 * lift_env;
            pose.head_tilt += (3.8 * side + 1.0 * flick) * lift_env;
        }
        // 飞机耳：双耳对称向两侧外压贴平（左耳负角逆时针、右耳正角顺时针），伴随微缩颈、轻微偏头与极轻眯眼。
        MicroId::EarFlatten => {
            let press = smoothstep01(w);
            let (flatten_deg, tilt_deg, dip_px) = match active.variant % 3 {
                0 => (22.0f32, 0.0f32, 2.0f32),
                1 => (26.0, 2.8, 2.4),
                _ => (20.0, -2.6, 1.8),
            };
            let jitter = hold_progress(active).map_or(0.0, |p| {
                if p >= 0.65 {
                    let q = ((p - 0.65) / 0.35).clamp(0.0, 1.0);
                    (q * TAU * 1.5).sin() * (1.0 - q) * 2.2
                } else {
                    0.0
                }
            });
            let spread = (flatten_deg + jitter) * press;
            pose.ear_l = fin(pose.ear_l, 0.0) - spread;
            pose.ear_r = fin(pose.ear_r, 0.0) + spread;
            pose.head_dy = fin(pose.head_dy, 0.0) + dip_px * press;
            pose.head_tilt = fin(pose.head_tilt, 0.0) + tilt_deg * press;
            let base_open = fin(pose.eye_open, 1.0).clamp(0.0, 1.0);
            pose.eye_open = lerp(base_open, base_open.min(0.78), press);
        }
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
        _ => {}
    }
}
