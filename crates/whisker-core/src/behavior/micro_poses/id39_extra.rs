//! ID-39 扩展轻细节微动作（`WhiskerSplay`/`ChirpChatter`/`CheekRub`/`TailTipFlick`/`EarSwivel`/`PawTuckShift`/`ChinStretch`）的姿态叠加曲线。

use std::f32::consts::{PI, TAU};

use crate::pose::Pose;

use super::{
    super::micro::{ActiveMicro, MicroId},
    fin, hold_progress, lerp, smoothstep01,
};

pub(super) fn apply(active: ActiveMicro, w: f32, pose: &mut Pose) {
    match active.id {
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
        // 换爪重垫/卧姿微调：左/右前爪交替微抬收垫并伴极轻微重心起伏（仅改 PAWS|BODY 通道，3 种 smoothstep 变体）。
        MicroId::PawTuckShift => {
            let env_s = smoothstep01(w);
            let hold_p = hold_progress(active);
            let (dx0, dx1, lift0, lift1, dy_d, squash_d, tilt_d) = match active.variant % 3 {
                0 => {
                    let lift = hold_p.map_or(0.0, |p| (p * PI).sin());
                    (
                        -2.4f32 - 1.2 * lift,
                        -1.2f32,
                        1.4f32 + 3.2 * lift,
                        0.8f32,
                        1.2f32 + 0.5 * lift,
                        -0.045f32,
                        1.4f32 * lift,
                    )
                }
                1 => {
                    let lift = hold_p.map_or(0.0, |p| (p * PI).sin());
                    (
                        -1.2,
                        -2.4 - 1.2 * lift,
                        0.8,
                        1.4 + 3.2 * lift,
                        1.2 + 0.5 * lift,
                        -0.045,
                        -1.4 * lift,
                    )
                }
                _ => {
                    let wave = hold_p.map_or(0.0, |p| (p * TAU).sin());
                    let l_pulse = wave.max(0.0);
                    let r_pulse = (-wave).max(0.0);
                    (
                        -2.2 - 1.0 * l_pulse,
                        -2.2 - 1.0 * r_pulse,
                        1.2 + 2.8 * l_pulse,
                        1.2 + 2.8 * r_pulse,
                        1.5,
                        -0.055,
                        -1.2 * wave,
                    )
                }
            };
            pose.leg_dx[0] = fin(pose.leg_dx[0], 0.0) + dx0 * env_s;
            pose.leg_dx[1] = fin(pose.leg_dx[1], 0.0) + dx1 * env_s;
            pose.leg_lift[0] = (fin(pose.leg_lift[0], 0.0) + lift0 * env_s).max(0.0);
            pose.leg_lift[1] = (fin(pose.leg_lift[1], 0.0) + lift1 * env_s).max(0.0);
            pose.paw_lift[0] = (fin(pose.paw_lift[0], 0.0) + lift0 * env_s).max(0.0);
            pose.paw_lift[1] = (fin(pose.paw_lift[1], 0.0) + lift1 * env_s).max(0.0);
            let base_spread = fin(pose.paw_spread, 0.0).clamp(0.0, 1.0);
            pose.paw_spread = lerp(base_spread, 0.0, 0.6 * env_s).clamp(0.0, 1.0);
            pose.body_dy = fin(pose.body_dy, 0.0) + dy_d * env_s;
            pose.body_squash = (fin(pose.body_squash, 1.0) + squash_d * env_s).max(0.65);
            pose.body_tilt = fin(pose.body_tilt, 0.0) + tilt_d * env_s;
        }
        // 抬头舒颈/伸下巴：温和仰头拉长颈线并轻舒胸背，hold 段自然微扬/轻侧仰（仅改 HEAD|BODY 通道，3 种变体）。
        MicroId::ChinStretch => {
            let env_s = smoothstep01(w);
            let hold_p = hold_progress(active);
            let win = hold_p.map_or(0.0, |p| (p * PI).sin());
            let (hdx, hdy, tilt, neck, bdy, squash_d, btilt, arch) = match active.variant % 3 {
                0 => (
                    1.6f32 + 0.4 * win,
                    -(2.8f32 + 0.8 * win),
                    -(5.5f32 + 1.5 * win),
                    0.20f32 + 0.05 * win,
                    -1.0f32,
                    0.035f32,
                    -2.0f32,
                    -0.06f32,
                ),
                1 => (
                    1.2 + 0.3 * win,
                    -(2.5 + 0.7 * win),
                    6.2 + 1.6 * win,
                    0.18 + 0.05 * win,
                    -0.8,
                    0.03,
                    -1.6,
                    -0.05,
                ),
                _ => {
                    let sway = hold_p.map_or(0.0, |p| (p * TAU).sin() * win);
                    (
                        2.0 + 0.4 * win,
                        -(3.1 + 0.6 * win),
                        -(6.0 + 1.8 * sway),
                        0.22 + 0.05 * win,
                        -1.2,
                        0.04,
                        -2.4,
                        -0.07,
                    )
                }
            };
            pose.head_dx = fin(pose.head_dx, 0.0) + hdx * env_s;
            pose.head_dy = fin(pose.head_dy, 0.0) + hdy * env_s;
            pose.head_tilt = fin(pose.head_tilt, 0.0) + tilt * env_s;
            pose.neck_stretch = (fin(pose.neck_stretch, 0.0) + neck * env_s).clamp(0.0, 1.0);
            pose.body_dy = fin(pose.body_dy, 0.0) + bdy * env_s;
            pose.body_squash = (fin(pose.body_squash, 1.0) + squash_d * env_s).clamp(0.65, 1.30);
            pose.body_tilt = fin(pose.body_tilt, 0.0) + btilt * env_s;
            pose.spine_arch = (fin(pose.spine_arch, 0.0) + arch * env_s).clamp(-1.0, 1.0);
        }
        _ => {}
    }
}
