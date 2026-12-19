//! ID-39 扩展轻细节微动作后段（`TailTipFlick`/`EarSwivel`/`PawTuckShift`/`ChinStretch`/`NoseTwitch`/`ShoulderRoll`）的姿态叠加曲线。

use std::f32::consts::{PI, TAU};

use crate::pose::Pose;

use super::{
    super::micro::{ActiveMicro, MicroId},
    fin, hold_progress, lerp, smoothstep01,
};

pub(super) fn apply(active: ActiveMicro, w: f32, pose: &mut Pose) {
    match active.id {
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
        // 轻耸鼻尖/嗅空气微颤：短促高频微耸鼻尖与轻仰嗅空气，仅改 HEAD 通道（3 种 smoothstep 变体）。
        MicroId::NoseTwitch => {
            let env_s = smoothstep01(w);
            let hold_p = hold_progress(active);
            let win = hold_p.map_or(0.0, |p| (p * PI).sin());
            let (cycles, hdx, hdy, tilt, neck, dx_a, dy_a, tilt_a, neck_a) = match active.variant
                % 3
            {
                0 => (
                    3.0f32, 1.2f32, -1.0f32, -1.6f32, 0.06f32, 0.5f32, -0.9f32, -1.2f32, 0.04f32,
                ),
                1 => (2.0, 0.8, -1.8, -3.2, 0.09, 0.35, -0.7, -1.0, 0.04),
                _ => (2.5, 1.5, -0.9, 3.4, 0.07, 0.45, -0.75, 1.1, 0.03),
            };
            let twitch = hold_p.map_or(0.0, |p| (p * TAU * cycles).sin().abs() * win);
            pose.head_dx = fin(pose.head_dx, 0.0) + (hdx + dx_a * twitch) * env_s;
            pose.head_dy = fin(pose.head_dy, 0.0) + (hdy + dy_a * twitch) * env_s;
            pose.head_tilt = fin(pose.head_tilt, 0.0) + (tilt + tilt_a * twitch) * env_s;
            pose.neck_stretch =
                (fin(pose.neck_stretch, 0.0) + (neck + neck_a * twitch) * env_s).clamp(0.0, 1.0);
        }
        // 轻舒肩胛/前胸微展：轻提肩胛后舒展、微侧肩舒背、前胸微挺配点头舒缓（仅改 BODY|HEAD 通道，3 种 smoothstep 变体）。
        MicroId::ShoulderRoll => {
            let env_s = smoothstep01(w);
            let hold_p = hold_progress(active);
            let win = hold_p.map_or(0.0, |p| (p * PI).sin());
            let (bdy, squash_d, btilt, arch, hdx, hdy, htilt, neck) = match active.variant % 3 {
                0 => (
                    -(1.6f32 + 0.8 * win),
                    0.045f32 + 0.02 * win,
                    -(2.6f32 + 1.4 * win),
                    -(0.09f32 + 0.05 * win),
                    1.0f32 + 0.5 * win,
                    -(1.4f32 + 0.6 * win),
                    -(2.4f32 + 1.0 * win),
                    0.12f32 + 0.05 * win,
                ),
                1 => {
                    let sway = hold_p.map_or(0.0, |p| (p * TAU).sin() * win);
                    (
                        -(1.3 + 0.5 * win),
                        0.038 + 0.015 * win,
                        -2.0 + 2.2 * sway,
                        -(0.07 + 0.04 * win),
                        0.8 + 0.4 * win,
                        -(1.1 + 0.5 * win),
                        2.8 + 1.4 * sway,
                        0.10 + 0.04 * win,
                    )
                }
                _ => (
                    -(1.8 + 0.7 * win),
                    0.05 + 0.02 * win,
                    -(3.0 + 1.2 * win),
                    -(0.11 + 0.05 * win),
                    1.4 + 0.4 * win,
                    -(1.2 - 0.9 * win),
                    -(1.8 + 1.6 * win),
                    0.14 + 0.05 * win,
                ),
            };
            pose.body_dy = fin(pose.body_dy, 0.0) + bdy * env_s;
            pose.body_squash = (fin(pose.body_squash, 1.0) + squash_d * env_s).clamp(0.65, 1.30);
            pose.body_tilt = fin(pose.body_tilt, 0.0) + btilt * env_s;
            pose.spine_arch = (fin(pose.spine_arch, 0.0) + arch * env_s).clamp(-1.0, 1.0);
            pose.head_dx = fin(pose.head_dx, 0.0) + hdx * env_s;
            pose.head_dy = fin(pose.head_dy, 0.0) + hdy * env_s;
            pose.head_tilt = fin(pose.head_tilt, 0.0) + htilt * env_s;
            pose.neck_stretch = (fin(pose.neck_stretch, 0.0) + neck * env_s).clamp(0.0, 1.0);
        }
        _ => {}
    }
}
