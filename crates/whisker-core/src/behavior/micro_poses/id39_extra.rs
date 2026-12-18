//! ID-39 扩展轻细节微动作中段（`WhiskerSplay`/`ChirpChatter`/`CheekRub`）的姿态叠加曲线。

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
        _ => {}
    }
}
