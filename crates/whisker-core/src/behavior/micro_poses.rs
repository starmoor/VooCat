//! 16 个内置过程微动作的姿态叠加曲线（所有旋转角单位均为度）。

use std::f32::consts::{PI, TAU};

use crate::pose::{Emotion, Pose};

use super::{
    geom::local_to_pose_gaze_x,
    micro::{ActiveMicro, MicroId},
};

fn lerp(a: f32, b: f32, w: f32) -> f32 {
    a + (b - a) * w
}

/// 16 个内置微动作的姿态曲线（所有旋转角单位为度）。
pub(super) fn apply_micro(active: ActiveMicro, pose: &mut Pose) {
    let w = active.weight();
    if w <= 0.0 || !w.is_finite() {
        return;
    }
    let total = active.id.spec().envelope.total_ms().max(1) as f32;
    let u = (active.elapsed_ms as f32 / total).clamp(0.0, 1.0);
    let t = active.elapsed_ms as f32 / 1000.0;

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
        MicroId::ScruffStruggle => {
            let claw = (t * 13.0).sin();
            let kick = (t * 11.0 + 0.9).sin();
            let twist = (t * 8.0).sin();
            pose.ear_l = lerp(pose.ear_l, -28.0 + claw * 3.5, w);
            pose.ear_r = lerp(pose.ear_r, 24.0 - claw * 3.5, w);
            pose.body_dx = lerp(pose.body_dx, twist * 3.0, w);
            pose.body_tilt = lerp(pose.body_tilt, twist * 8.0, w);
            pose.spine_arch = lerp(pose.spine_arch, 0.25 + 0.14 * twist.abs(), w);
            pose.dangle = lerp(pose.dangle, 0.35, w);
            pose.head_tilt = lerp(pose.head_tilt, -twist * 8.5, w);
            pose.leg_dx[0] = lerp(pose.leg_dx[0], 4.8 + claw * 5.0, w);
            pose.leg_dx[1] = lerp(pose.leg_dx[1], 4.8 - claw * 5.0, w);
            pose.leg_lift[0] = lerp(pose.leg_lift[0], 4.0 + claw.max(0.0) * 5.0, w);
            pose.leg_lift[1] = lerp(pose.leg_lift[1], 4.0 + (-claw).max(0.0) * 5.0, w);
            pose.leg_dx[2] = lerp(pose.leg_dx[2], -2.6 + kick * 5.5, w);
            pose.leg_dx[3] = lerp(pose.leg_dx[3], -2.6 - kick * 5.5, w);
            pose.leg_lift[2] = lerp(pose.leg_lift[2], kick.max(0.0) * 4.5, w);
            pose.leg_lift[3] = lerp(pose.leg_lift[3], (-kick).max(0.0) * 4.5, w);
            pose.paw_spread = pose.paw_spread.max(0.92 * w);
            pose.blush = lerp(pose.blush, 0.78, w);
            pose.fur_puff = lerp(pose.fur_puff, 0.52, w);
            pose.tail_lift = lerp(pose.tail_lift, 14.0, w);
            pose.tail_wag = lerp(pose.tail_wag, twist * 24.0, w);
        }
        MicroId::HeldCurl => {
            pose.dangle = lerp(pose.dangle, 0.22, w);
            pose.spine_arch = lerp(pose.spine_arch, 0.42, w);
            pose.body_squash = lerp(pose.body_squash, 0.88, w);
            pose.leg_dx = [
                lerp(pose.leg_dx[0], -3.5, w),
                lerp(pose.leg_dx[1], -2.8, w),
                lerp(pose.leg_dx[2], 4.0, w),
                lerp(pose.leg_dx[3], 3.2, w),
            ];
            pose.leg_lift = [
                lerp(pose.leg_lift[0], 5.0, w),
                lerp(pose.leg_lift[1], 4.5, w),
                lerp(pose.leg_lift[2], 4.5, w),
                lerp(pose.leg_lift[3], 4.0, w),
            ];
            pose.tail_lift = lerp(pose.tail_lift, -18.0, w);
            pose.tail_wag = lerp(pose.tail_wag, -32.0, w);
            if active.variant & 1 == 0 {
                pose.eye_open = lerp(pose.eye_open, 0.36, w);
            } else {
                pose.eye_open = lerp(pose.eye_open, 1.0, w);
                pose.pupil_scale = lerp(pose.pupil_scale, 1.24, w);
            }
        }
        MicroId::Sneeze => {
            let ms = active.elapsed_ms as f32;
            if ms < 250.0 {
                let a = (ms / 250.0).clamp(0.0, 1.0);
                pose.head_tilt -= 16.0 * a;
                pose.head_dy -= 2.5 * a;
                pose.body_squash += 0.06 * a;
                pose.eye_open = lerp(pose.eye_open, 0.12, a);
            } else if ms < 450.0 {
                let b = ((ms - 250.0) / 200.0).clamp(0.0, 1.0);
                let peak = (b * PI).sin().max(0.5);
                pose.head_tilt += 22.0 * peak;
                pose.head_dy += 4.5 * peak;
                pose.body_squash -= 0.16 * peak;
                pose.body_tilt += 6.0 * peak;
                pose.eye_open = 0.0;
            } else {
                let r = ((ms - 450.0) / 350.0).clamp(0.0, 1.0);
                let damp = 1.0 - r;
                pose.head_tilt += (r * PI * 6.0).sin() * 14.0 * damp;
                pose.eye_open = lerp(0.25, pose.eye_open, r);
            }
        }
        MicroId::Stumble => {
            pose.body_tilt += 11.0 * w;
            pose.body_squash -= 0.14 * w;
            pose.body_dy += 3.5 * w;
            let slip = (u * PI * 3.0).sin() * w;
            pose.leg_dx[0] += 4.0 * slip;
            pose.leg_dx[1] -= 3.5 * slip;
            pose.leg_lift[2] += 3.5 * w;
            pose.tail_lift += 26.0 * w;
            pose.tail_wag += (u * PI * 4.0).sin() * 18.0 * w;
        }
        MicroId::TailGlance => {
            pose.head_tilt -= 16.0 * w;
            pose.head_dx -= 3.5 * w;
            pose.tail_lift += 16.0 * w;
            pose.tail_wag += (u * PI * 3.0).sin() * 24.0 * w;
            if w > 0.15 {
                pose.gaze_x = local_to_pose_gaze_x(-0.88, pose.flip, pose.hind_antenna);
                pose.gaze_y = 0.35;
            }
        }
        MicroId::DreamKick => {
            let pulse = (u * PI * 4.0).sin().max(0.0) * w;
            match active.variant % 3 {
                0 => {
                    pose.leg_dx[0] += 3.2 * pulse;
                    pose.leg_lift[1] += 2.6 * pulse;
                }
                1 => {
                    pose.leg_dx[2] += 3.8 * pulse;
                    pose.leg_lift[3] += 2.8 * pulse;
                }
                _ => {
                    pose.tail_wag += (u * PI * 4.0).sin() * 16.0 * w;
                }
            }
        }
        MicroId::KeyboardMash => {
            let beat = (t * 28.0).sin();
            let slam = beat.abs() * w;
            pose.paw_lift[0] += 3.5 * w + 4.5 * slam;
            pose.paw_lift[1] += 3.5 * w + 4.5 * slam;
            pose.head_tilt += (t * 16.0).sin() * 8.5 * w;
            pose.head_dy += slam * 1.5;
            pose.paw_spread = (pose.paw_spread + 0.25 * w).clamp(0.0, 1.0);
        }
        MicroId::GroomPause => {
            pose.paw_lift[0] = lerp(pose.paw_lift[0], 11.0, w);
            pose.tongue_out = lerp(pose.tongue_out, 0.0, w);
            // 竖腿舔毛停顿时略微放松下放后腿避免像定格，但保持 >= 0.20 不跨过 0.15 的视线符号阈值。
            if pose.hind_antenna > 0.20 {
                let lowered = (pose.hind_antenna * 0.72).max(0.20);
                pose.hind_antenna = lerp(pose.hind_antenna, lowered, w);
            }
            pose.head_dip = lerp(pose.head_dip, 0.0, w);
            pose.head_dx = lerp(pose.head_dx, 2.0, w);
            pose.head_dy = lerp(pose.head_dy, -0.8, w);
            pose.head_tilt = lerp(pose.head_tilt, -7.0, w);
            pose.eye_open = lerp(pose.eye_open, 1.0, w);
            pose.pupil_scale = lerp(pose.pupil_scale, 1.24, w);
            if w > 0.15 {
                pose.gaze_x = local_to_pose_gaze_x(0.82, pose.flip, pose.hind_antenna);
                pose.gaze_y = -0.10;
            }
            if w > 0.3 {
                pose.emotion = Emotion::Curious;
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
            let s = w.clamp(0.0, 1.0);
            let close = s * s * (3.0 - 2.0 * s);
            let base_open = if pose.eye_open.is_finite() {
                pose.eye_open.clamp(0.0, 1.0)
            } else {
                1.0
            };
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
            let s = w.clamp(0.0, 1.0);
            let lift_env = s * s * (3.0 - 2.0 * s);
            let paw = (active.variant & 1) as usize;
            let side = if paw == 0 { 1.0f32 } else { -1.0f32 };
            let env = active.id.spec().envelope;
            let a = env.attack_ms as f32;
            let h = (env.hold_ms as f32).max(1.0);
            let ms = active.elapsed_ms as f32;
            let flick = if ms >= a && ms < a + h {
                let p = ((ms - a) / h).clamp(0.0, 1.0);
                let damp = 1.0 - 0.55 * p;
                let cycles = if active.variant % 4 < 2 { 2.5 } else { 3.0 };
                (p * TAU * cycles).sin() * damp
            } else {
                0.0
            };
            let lift_delta = ((7.5 + 3.2 * flick.abs()) * lift_env).max(0.0);
            let dx_delta = (3.2 + 4.4 * flick) * lift_env;
            // 坐姿由 paw_lift 驱动、站姿由 leg_lift/leg_dx 驱动，二者在 ik.rs 互斥读取，不重复叠加。
            pose.paw_lift[paw] += lift_delta;
            pose.leg_lift[paw] += lift_delta;
            pose.leg_dx[paw] += dx_delta;
            let base_spread = if pose.paw_spread.is_finite() {
                pose.paw_spread.clamp(0.0, 1.0)
            } else {
                0.0
            };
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
            let s = w.clamp(0.0, 1.0);
            let press = s * s * (3.0 - 2.0 * s);
            let (flatten_deg, tilt_deg, dip_px) = match active.variant % 3 {
                0 => (22.0f32, 0.0f32, 2.0f32),
                1 => (26.0, 2.8, 2.4),
                _ => (20.0, -2.6, 1.8),
            };
            let env = active.id.spec().envelope;
            let a = env.attack_ms as f32;
            let h = (env.hold_ms as f32).max(1.0);
            let ms = active.elapsed_ms as f32;
            let jitter = if ms >= a && ms < a + h {
                let p = ((ms - a) / h).clamp(0.0, 1.0);
                if p >= 0.65 {
                    let q = ((p - 0.65) / 0.35).clamp(0.0, 1.0);
                    (q * TAU * 1.5).sin() * (1.0 - q) * 2.2
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let spread = (flatten_deg + jitter) * press;
            let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
            pose.ear_l = fin(pose.ear_l, 0.0) - spread;
            pose.ear_r = fin(pose.ear_r, 0.0) + spread;
            pose.head_dy = fin(pose.head_dy, 0.0) + dip_px * press;
            pose.head_tilt = fin(pose.head_tilt, 0.0) + tilt_deg * press;
            let base_open = fin(pose.eye_open, 1.0).clamp(0.0, 1.0);
            pose.eye_open = lerp(base_open, base_open.min(0.78), press);
        }
        // 坐姿卷尾收爪：从容贴身卷尾、短暂停留微翘尾尖再舒展，3 种自然放松变体。
        MicroId::TailWrap => {
            let s = w.clamp(0.0, 1.0);
            let wrap = s * s * (3.0 - 2.0 * s);
            let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
            let env = active.id.spec().envelope;
            let a = env.attack_ms as f32;
            let h = (env.hold_ms as f32).max(1.0);
            let ms = active.elapsed_ms as f32;
            let hold_p = if ms >= a && ms < a + h {
                Some(((ms - a) / h).clamp(0.0, 1.0))
            } else {
                None
            };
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
            let s = w.clamp(0.0, 1.0);
            let env_s = s * s * (3.0 - 2.0 * s);
            let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
            let env = active.id.spec().envelope;
            let a = env.attack_ms as f32;
            let h = (env.hold_ms as f32).max(1.0);
            let ms = active.elapsed_ms as f32;
            let hold_p = if ms >= a && ms < a + h {
                Some(((ms - a) / h).clamp(0.0, 1.0))
            } else {
                None
            };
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groom_pause_relaxes_hind_antenna_without_crossing_gaze_threshold() {
        let pause = ActiveMicro {
            id: MicroId::GroomPause,
            elapsed_ms: 350,
            variant: 0,
        };
        let mut hind = Pose {
            hind_antenna: 0.95,
            ..Pose::default()
        };
        apply_micro(pause, &mut hind);
        assert!(hind.hind_antenna < 0.80 && hind.hind_antenna > 0.50);
        let mut low = Pose {
            hind_antenna: 0.22,
            ..Pose::default()
        };
        apply_micro(pause, &mut low);
        assert!(low.hind_antenna >= 0.20 && low.hind_antenna <= 0.22);
        let mut face = Pose {
            hind_antenna: 0.0,
            ..Pose::default()
        };
        apply_micro(pause, &mut face);
        assert_eq!(face.hind_antenna, 0.0);
    }
}
