//! 跳跃四段真猫生物力学帧姿态合成：蓄力下蹲 -> 蹬地窜起 -> 过顶微收 -> 俯冲伸爪落地缓冲。

use super::*;

/// 跳跃三阶段（蓄力、飞行、落地缓冲）姿态；所有旋转字段单位均为度（见 ADR-002）。
pub(super) fn apply_jump(j: &JumpState, pose: &mut Pose) {
    match j.phase {
        JumpPhase::Anticipation => {
            // 1. 蓄力下蹲：塌腰压低、后腿收紧蹬蓄、压耳盯住目标落点。
            let u = (j.phase_ms as f32 / j.phase_dur_ms.max(1) as f32).clamp(0.0, 1.0);
            let s = smoothstep(u);
            pose.dangle = 0.0;
            pose.body_squash = 1.0 - 0.24 * s;
            pose.spine_stretch = -0.24 * s;
            pose.limb_stretch = -0.18 * s;
            pose.neck_stretch = -0.12 * s;
            pose.spine_arch = -0.32 * s;
            pose.body_dy = 7.5 * s;
            pose.body_tilt = 6.0 * s;
            pose.leg_dx = [-4.5 * s, -4.0 * s, -6.5 * s, -6.0 * s];
            pose.leg_lift = [0.0; 4];
            pose.head_dy = 4.5 * s;
            pose.head_tilt = -5.0 * s;
            pose.ear_l = -14.0 * s;
            pose.ear_r = -14.0 * s;
            pose.tail_lift = -8.0 * s;
            pose.paw_spread = 0.40 * s;
            pose.eye_open = 1.0;
            pose.pupil_scale = 1.20;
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
            // 上升（vy < 0 -> pitch < 0）、过顶（pitch ≈ 0）、下降俯冲（vy > 0 -> pitch > 0）三段平滑过渡。
            let ascend = (-pitch).max(0.0);
            let descend = pitch.max(0.0);
            let apex = (1.0 - pitch.abs()).max(0.0);

            // 彻底移除滞空垂坠感与地面接触影。
            pose.dangle = 0.0;
            pose.ground_alpha = 0.0;
            pose.landing_dust = 0.0;

            // 2. 蹬地窜起：爆发拉长躯干与四肢，大幅仰起；3. 过顶微收；4. 俯冲伸爪探地。
            pose.spine_stretch = 0.80 * ascend + 0.15 * apex + 0.45 * descend;
            pose.limb_stretch = 0.85 * ascend + 0.10 * apex + 0.65 * descend;
            pose.neck_stretch = 0.55 * ascend + 0.15 * apex + 0.35 * descend;
            pose.body_squash = 1.10 * ascend + 0.96 * apex + 1.04 * descend;
            pose.body_dy = -4.0 * ascend - 1.5 * apex + 2.0 * descend;
            pose.spine_arch = -0.22 * ascend + 0.26 * apex - 0.14 * descend;
            pose.body_tilt = -26.0 * ascend + 23.0 * descend;
            pose.head_dy = -3.0 * ascend + 1.5 * descend;
            pose.head_tilt = -8.0 * ascend + 7.0 * descend;

            // 双前爪：起跳前上方大幅探出，过顶微收，下降向前下方伸直准备接住冲击；
            // 双后腿：起跳向后下方猛蹬拉直，过顶微收，下降向后上方收起。
            pose.leg_dx = [
                21.0 * ascend + 4.0 * apex + 19.0 * descend,
                18.0 * ascend + 2.0 * apex + 16.0 * descend,
                -21.0 * ascend - 4.0 * apex - 12.0 * descend,
                -18.0 * ascend - 2.0 * apex - 10.0 * descend,
            ];
            pose.leg_lift = [
                20.0 * ascend + 8.0 * apex - 2.0 * descend,
                18.0 * ascend + 7.0 * apex - 1.0 * descend,
                12.0 * ascend + 8.0 * apex + 14.0 * descend,
                10.0 * ascend + 7.0 * apex + 12.0 * descend,
            ];
            pose.eye_open = 1.0;
            pose.ear_l = -16.0 * ascend - 10.0 * apex - 18.0 * descend;
            pose.ear_r = -16.0 * ascend - 10.0 * apex - 18.0 * descend;
            pose.tail_lift = -4.0 * ascend + 8.0 * apex + 22.0 * descend;
            pose.paw_spread = 0.55 * ascend + 0.35 * apex + 0.85 * descend;
            pose.pupil_scale = 1.26;
            pose.emotion = Emotion::Curious;
        }
        JumpPhase::Landing => {
            // 5. 落地压扁缓冲：干脆压缩再敏捷回弹站稳。
            let u = (j.phase_ms as f32 / j.phase_dur_ms.max(1) as f32).clamp(0.0, 1.0);
            let cushion = (u * PI).sin();
            pose.dangle = 0.0;
            pose.body_squash = 1.0 - 0.26 * cushion;
            pose.spine_stretch = -0.18 * cushion;
            pose.limb_stretch = -0.12 * cushion;
            pose.body_dy = 7.0 * cushion;
            pose.spine_arch = 0.24 * cushion;
            pose.body_tilt = 4.0 * cushion;
            pose.head_dy = 5.0 * cushion;
            pose.ear_l = -11.0 * cushion;
            pose.ear_r = -11.0 * cushion;
            pose.tail_lift = 14.0 * cushion;
            pose.paw_spread = 0.55 * cushion;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{JumpKind, SurfaceId, solve_parabola};

    fn sample_jump(phase: JumpPhase, phase_ms: u64, phase_dur_ms: u64) -> JumpState {
        let p0 = Point::new(400, 1000);
        let p1 = Point::new(620, 760);
        let plan = JumpPlan {
            kind: JumpKind::JumpUp,
            target: SurfaceId::WindowTop { id: 1, pid: 1 },
            target_seg: 0,
            takeoff_x: p0.x,
            land_foot: p1,
        };
        let arc = solve_parabola(p0, p1, 0, 1.0).expect("valid jump arc");
        JumpState {
            plan,
            phase,
            phase_ms,
            phase_dur_ms,
            takeoff_surface: SurfaceId::WorkFloor(0),
            arc: Some(arc),
        }
    }

    #[test]
    fn jump_pose_exhibits_real_cat_biomechanics_across_all_phases() {
        // 1) 蓄力下蹲：显著压扁与负向脊柱压缩、塌腰。
        let mut ant = Pose::default();
        apply_jump(&sample_jump(JumpPhase::Anticipation, 200, 200), &mut ant);
        assert!(ant.body_squash <= 0.78, "body_squash={}", ant.body_squash);
        assert!(
            ant.spine_stretch <= -0.20,
            "spine_stretch={}",
            ant.spine_stretch
        );
        assert!(ant.spine_arch <= -0.25, "spine_arch={}", ant.spine_arch);

        // 2) 蹬地窜起上升段：大拉伸、仰身、双前爪前伸、双后腿后蹬、零地面影。
        let j_up = sample_jump(JumpPhase::Flight, 15, 600);
        let mut up = Pose {
            ground_alpha: 0.9,
            ..Pose::default()
        };
        apply_jump(&j_up, &mut up);
        assert!(
            up.spine_stretch >= 0.5,
            "spine_stretch={}",
            up.spine_stretch
        );
        assert!(up.limb_stretch >= 0.5, "limb_stretch={}", up.limb_stretch);
        assert!(up.body_tilt <= -18.0, "body_tilt={}", up.body_tilt);
        assert!(up.leg_dx[0] >= 15.0 && up.leg_dx[2] <= -15.0);
        assert_eq!(up.dangle, 0.0);
        assert_eq!(up.ground_alpha, 0.0);

        // 3) 俯冲下降段：彻底零 dangle、前倾俯冲、前爪探地伸展。
        let p0_down = Point::new(400, 500);
        let p1_down = Point::new(660, 1000);
        let arc_down = solve_parabola(p0_down, p1_down, 0, 1.0).expect("valid down arc");
        let dur_ms = (arc_down.duration * 1000.0).round() as u64;
        let j_down = JumpState {
            plan: JumpPlan {
                kind: JumpKind::JumpDown,
                target: SurfaceId::WorkFloor(0),
                target_seg: 0,
                takeoff_x: p0_down.x,
                land_foot: p1_down,
            },
            phase: JumpPhase::Flight,
            phase_ms: dur_ms.saturating_sub(15),
            phase_dur_ms: dur_ms,
            takeoff_surface: SurfaceId::WindowTop { id: 1, pid: 1 },
            arc: Some(arc_down),
        };
        let mut down = Pose::default();
        apply_jump(&j_down, &mut down);
        assert_eq!(down.dangle, 0.0, "下降段严禁残留 dangle");
        assert!(down.body_tilt >= 15.0, "body_tilt={}", down.body_tilt);
        assert!(down.leg_dx[0] >= 14.0, "前爪应向前探出: {}", down.leg_dx[0]);
        assert!(down.paw_spread >= 0.70, "paw_spread={}", down.paw_spread);
        assert_eq!(down.ground_alpha, 0.0);

        // 4) 落地压扁缓冲：干脆压扁并具脊柱压缩弹性。
        let mut land = Pose::default();
        apply_jump(&sample_jump(JumpPhase::Landing, 90, 180), &mut land);
        assert!(land.body_squash <= 0.78, "body_squash={}", land.body_squash);
        assert!(
            land.spine_stretch <= -0.14,
            "spine_stretch={}",
            land.spine_stretch
        );
    }
}
