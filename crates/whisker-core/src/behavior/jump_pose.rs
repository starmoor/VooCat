//! 跳跃三阶段（蓄力、飞行、落地缓冲）的帧姿态合成。

use super::*;

/// 跳跃三阶段（蓄力、飞行、落地缓冲）姿态；所有旋转字段单位均为度（见 ADR-002）。
pub(super) fn apply_jump(j: &JumpState, pose: &mut Pose) {
    match j.phase {
        JumpPhase::Anticipation => {
            let u = (j.phase_ms as f32 / j.phase_dur_ms.max(1) as f32).clamp(0.0, 1.0);
            let s = smoothstep(u);
            pose.dangle = 0.0;
            pose.body_squash = 1.0 - 0.18 * s;
            pose.body_dy = 6.0 * s;
            pose.spine_arch = 0.22 * s;
            pose.body_tilt = 5.0 * s;
            pose.head_dy = 4.5 * s;
            pose.head_tilt = -4.0 * s;
            pose.ear_l = -10.0 * s;
            pose.ear_r = -10.0 * s;
            pose.tail_lift = -6.0 * s;
            pose.paw_spread = 0.35 * s;
            pose.eye_open = 1.0;
            pose.pupil_scale = 1.16;
            pose.emotion = Emotion::Curious;
        }
        JumpPhase::Flight => {
            let pitch = if let Some(arc) = j.arc {
                let vy = arc.vy_at(j.phase_ms as f64 / 1000.0);
                // 以重标定重力作尺度归一化，保证不同 DPI 下俯仰与伸展一致。
                let ref_vy = if arc.g.is_finite() {
                    (arc.g * 0.45).max(1.0)
                } else {
                    1.0
                };
                let raw = (vy / ref_vy) as f32;
                if raw.is_finite() {
                    raw.clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let ascend = (-pitch).max(0.0);
            let descend = pitch.max(0.0);
            let apex = 1.0 - pitch.abs();
            pose.dangle = 0.35 * descend;
            pose.body_squash = 1.08 + 0.08 * ascend + 0.02 * descend;
            pose.body_dy = -2.5 * ascend + 1.5 * descend;
            pose.spine_arch = -0.14 * ascend + 0.14 * apex - 0.10 * descend;
            pose.body_tilt = -16.0 * ascend + 14.0 * descend;
            pose.head_dy = -2.0 * ascend - 1.0 * descend;
            pose.head_tilt = -6.0 * ascend + 5.0 * descend;
            pose.leg_dx = [
                7.0 * ascend + 5.0 * descend,
                5.5 * ascend + 4.0 * descend,
                -8.0 * ascend - 3.0 * descend,
                -6.5 * ascend - 2.0 * descend,
            ];
            pose.leg_lift = [
                8.0 * ascend + 2.0 * descend,
                7.0 * ascend + 1.5 * descend,
                4.0 * ascend + 6.0 * descend,
                3.5 * ascend + 5.0 * descend,
            ];
            pose.eye_open = 1.0;
            pose.ear_l = -14.0 - 4.0 * descend;
            pose.ear_r = -14.0 - 4.0 * descend;
            pose.tail_lift = 14.0 + 12.0 * descend;
            pose.paw_spread = 0.45 + 0.30 * descend;
            pose.pupil_scale = 1.24;
            pose.emotion = Emotion::Curious;
        }
        JumpPhase::Landing => {
            let u = (j.phase_ms as f32 / j.phase_dur_ms.max(1) as f32).clamp(0.0, 1.0);
            let cushion = (u * PI).sin();
            pose.dangle = 0.0;
            pose.body_squash = 1.0 - 0.19 * cushion;
            pose.body_dy = 4.5 * cushion;
            pose.spine_arch = 0.20 * cushion;
            pose.body_tilt = 3.0 * cushion;
            pose.head_dy = 4.0 * cushion;
            pose.ear_l = -9.0 * cushion;
            pose.ear_r = -9.0 * cushion;
            pose.tail_lift = 12.0 * cushion;
            pose.paw_spread = 0.45 * cushion;
        }
    }
}
