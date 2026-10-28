//! 2D 骨骼惯性融合混合器 `RigBlender` 与弹簧阻尼积分器。

use super::*;

#[derive(Debug, Clone, Copy, Default)]
struct LegVel {
    hip: [f32; 2],
    knee: [f32; 2],
    paw: [f32; 2],
    width: f32,
    paw_spread: f32,
    pad_vis: f32,
}

/// 弹簧阻尼速度状态，与 `RigPose` 连续字段一一对应。
#[derive(Debug, Clone, Copy, Default)]
struct RigVel {
    pelvis: [f32; 2],
    chest: [f32; 2],
    neck: [f32; 2],
    head: [f32; 2],
    head_tilt: f32,
    body_squash: f32,
    torso_belly_drop: f32,
    torso_back_arch: f32,
    sit_blend: f32,
    lie_blend: f32,
    dangle: f32,
    legs: [LegVel; 4],
    tail: [[f32; 2]; 4],
    ear_l: f32,
    ear_r: f32,
    gaze_x: f32,
    gaze_y: f32,
    gaze_screen_x: f32,
    pupil_scale: f32,
    tongue_out: f32,
    mouth_open: f32,
    fur_puff: f32,
    hind_antenna: f32,
    facing_scale: f32,
    head_yaw: f32,
    tail_yaw: f32,
}

/// 连续 Active Ragdoll 骨骼物理混合器：
/// - 任何动作切换、打断都保留当前位置与速度，绝不突兀回弹；
/// - 响应窗口移动/拖拽产生的加速度与落地/摸头冲量；
/// - 悬空拖拽时四肢和尾巴降低刚度并带轻欠阻尼，呈现自然布娃娃摆荡。
#[derive(Debug, Clone)]
pub struct RigBlender {
    current: Option<RigPose>,
    vel: RigVel,
}

impl Default for RigBlender {
    fn default() -> Self {
        Self::new()
    }
}

impl RigBlender {
    pub fn new() -> Self {
        Self {
            current: None,
            vel: RigVel::default(),
        }
    }

    /// 重置内部状态（例如开箱传送出场时）。
    pub fn reset(&mut self) {
        self.current = None;
        self.vel = RigVel::default();
    }

    /// 注入瞬时物理冲量（例如松手落地缓冲、扑落着地、被摸头弹一下）。
    /// `dx`/`dy` 为逻辑像素/秒的速度增量，`tilt_deg` 为头部角速度增量。
    pub fn apply_impulse(&mut self, dx: f32, dy: f32, tilt_deg: f32) {
        if self.current.is_none() || !dx.is_finite() || !dy.is_finite() || !tilt_deg.is_finite() {
            return;
        }
        let sign = self
            .current
            .map(|c| if c.facing_scale < 0.0 { -1.0 } else { 1.0 })
            .unwrap_or(1.0);
        let ldx = dx * sign;
        self.vel.pelvis[0] += ldx * 0.55;
        self.vel.pelvis[1] += dy * 0.55;
        self.vel.chest[0] += ldx * 0.45;
        self.vel.chest[1] += dy * 0.45;
        self.vel.head[0] += ldx * 0.35;
        self.vel.head[1] += dy * 0.65;
        self.vel.head_tilt += tilt_deg;
        self.vel.body_squash -= (dy / 450.0).clamp(-1.8, 1.8);
        for i in 0..4 {
            self.vel.legs[i].paw[0] += ldx * 0.7;
            self.vel.legs[i].paw[1] += dy * 0.25;
            self.vel.legs[i].knee[0] += ldx * 0.5;
        }
        for i in 1..4 {
            let weight = i as f32 * 0.45;
            self.vel.tail[i][0] += ldx * weight;
            self.vel.tail[i][1] += dy * weight * 0.6;
        }
    }

    /// 骨骼是否仍在惯性过渡或摆荡中（为真时 World 维持 60fps 渲染）。
    pub fn is_settling(&self) -> bool {
        let Some(cur) = self.current else {
            return false;
        };
        let v = &self.vel;
        let speed_sq = v.pelvis[0] * v.pelvis[0]
            + v.pelvis[1] * v.pelvis[1]
            + v.head[0] * v.head[0]
            + v.head[1] * v.head[1]
            + v.tail[3][0] * v.tail[3][0]
            + v.tail[3][1] * v.tail[3][1]
            + v.legs[0].paw[0] * v.legs[0].paw[0]
            + v.legs[2].paw[1] * v.legs[2].paw[1];
        speed_sq > 12.0
            || cur.is_turning()
            || v.facing_scale.abs() > 0.05
            || v.head_yaw.abs() > 0.05
            || v.tail_yaw.abs() > 0.05
            || cur.dangle > 0.02
    }

    /// 推进一拍弹簧混合（无外力加速度）。
    pub fn step(&mut self, target: RigPose, dt_ms: f32) -> RigPose {
        self.step_with_forces(target, dt_ms, [0.0, 0.0])
    }

    /// 推进一拍带外力加速度的 Active Ragdoll 混合：
    /// `world_accel` 为窗口在屏幕坐标系下的加速度（逻辑像素/秒²），会向四肢、躯干与尾巴注入反向惯性力。
    pub fn step_with_forces(
        &mut self,
        target: RigPose,
        dt_ms: f32,
        world_accel: [f32; 2],
    ) -> RigPose {
        if !dt_ms.is_finite() || dt_ms <= 0.0 || dt_ms >= 250.0 {
            self.current = Some(target);
            self.vel = RigVel::default();
            return target;
        }
        let Some(mut cur) = self.current else {
            self.current = Some(target);
            self.vel = RigVel::default();
            return target;
        };

        let dt = (dt_ms / 1000.0).min(0.05);
        let dangling = target.dangle > 0.15 || cur.dangle > 0.15;
        let sleeping = target.lie_blend > 0.7 && !dangling;

        // 窗口加减速反向惯性注入到局部坐标系（猫拖拽/奔跑/急刹时的布娃娃甩动来源）
        let ax_screen = if world_accel[0].is_finite() {
            world_accel[0].clamp(-1800.0, 1800.0)
        } else {
            0.0
        };
        let ay_screen = if world_accel[1].is_finite() {
            world_accel[1].clamp(-1800.0, 1800.0)
        } else {
            0.0
        };
        let sign = if cur.facing_scale < 0.0 { -1.0 } else { 1.0 };
        let ax = -ax_screen * sign;
        let ay = -ay_screen;
        if ax.abs() > 1.0 || ay.abs() > 1.0 {
            let inertia = if dangling { 0.34 } else { 0.14 };
            self.vel.pelvis[0] += ax * inertia * 0.55 * dt;
            self.vel.pelvis[1] += ay * inertia * 0.45 * dt;
            self.vel.head[0] += ax * inertia * 0.25 * dt;
            self.vel.head_tilt += (-ax * 0.018 * inertia).clamp(-140.0, 140.0) * dt;
            for i in 0..4 {
                let limb_gain = if dangling { 0.65 } else { 0.12 };
                self.vel.legs[i].paw[0] += ax * limb_gain * dt;
                self.vel.legs[i].paw[1] += ay * limb_gain * 0.45 * dt;
                self.vel.legs[i].knee[0] += ax * limb_gain * 0.55 * dt;
            }
            for i in 1..4 {
                let tail_gain = (i as f32) * if dangling { 0.28 } else { 0.14 };
                self.vel.tail[i][0] += ax * tail_gain * dt;
                self.vel.tail[i][1] += ay * tail_gain * 0.45 * dt;
            }
        }

        // 可变刚度与阻尼：悬空拖拽时四肢和尾巴保持柔和摆荡并提高阻尼以抑制细碎抖动；正常时干脆不拖泥带水
        let w_body = if dangling {
            11.0
        } else if sleeping {
            10.0
        } else {
            15.0
        };
        let w_head = if dangling { 14.5 } else { 19.0 };
        let w_limb = if dangling { 8.0 } else { 17.5 };
        let w_tail = if dangling {
            6.5
        } else if sleeping {
            8.5
        } else {
            12.0
        };
        let zeta_limb = if dangling { 0.78 } else { 1.0 };
        let zeta_tail = if dangling { 0.74 } else { 0.82 };
        let w_gaze = 26.0;
        let w_head_turn = 17.0;
        let w_body_turn = 12.5;
        let w_tail_turn = 8.5;

        spring2(
            &mut cur.pelvis,
            &mut self.vel.pelvis,
            target.pelvis,
            w_body,
            dt,
        );
        spring2(
            &mut cur.chest,
            &mut self.vel.chest,
            target.chest,
            w_body,
            dt,
        );
        spring2(&mut cur.neck, &mut self.vel.neck, target.neck, w_head, dt);
        spring2(&mut cur.head, &mut self.vel.head, target.head, w_head, dt);
        spring1(
            &mut cur.head_tilt,
            &mut self.vel.head_tilt,
            target.head_tilt,
            w_head,
            dt,
        );
        spring1(
            &mut cur.body_squash,
            &mut self.vel.body_squash,
            target.body_squash,
            w_body,
            dt,
        );
        spring1(
            &mut cur.torso_belly_drop,
            &mut self.vel.torso_belly_drop,
            target.torso_belly_drop,
            w_body,
            dt,
        );
        spring1(
            &mut cur.torso_back_arch,
            &mut self.vel.torso_back_arch,
            target.torso_back_arch,
            w_body,
            dt,
        );
        spring1(
            &mut cur.sit_blend,
            &mut self.vel.sit_blend,
            target.sit_blend,
            w_body,
            dt,
        );
        spring1(
            &mut cur.lie_blend,
            &mut self.vel.lie_blend,
            target.lie_blend,
            w_body,
            dt,
        );
        spring1(
            &mut cur.dangle,
            &mut self.vel.dangle,
            target.dangle,
            16.0,
            dt,
        );

        for i in 0..4 {
            let v = &mut self.vel.legs[i];
            spring2(
                &mut cur.legs[i].hip,
                &mut v.hip,
                target.legs[i].hip,
                w_body,
                dt,
            );
            damped_spring2(
                &mut cur.legs[i].knee,
                &mut v.knee,
                target.legs[i].knee,
                w_limb,
                zeta_limb,
                dt,
            );
            damped_spring2(
                &mut cur.legs[i].paw,
                &mut v.paw,
                target.legs[i].paw,
                w_limb,
                zeta_limb,
                dt,
            );
            spring1(
                &mut cur.legs[i].width,
                &mut v.width,
                target.legs[i].width,
                w_body,
                dt,
            );
            spring1(
                &mut cur.legs[i].paw_spread,
                &mut v.paw_spread,
                target.legs[i].paw_spread,
                w_head,
                dt,
            );
            spring1(
                &mut cur.legs[i].pad_vis,
                &mut v.pad_vis,
                target.legs[i].pad_vis,
                w_head,
                dt,
            );
        }
        for i in 0..4 {
            if i == 0 {
                spring2(
                    &mut cur.tail[0],
                    &mut self.vel.tail[0],
                    target.tail[0],
                    w_body,
                    dt,
                );
            } else {
                damped_spring2(
                    &mut cur.tail[i],
                    &mut self.vel.tail[i],
                    target.tail[i],
                    w_tail,
                    zeta_tail,
                    dt,
                );
            }
        }

        spring1(
            &mut cur.ear_l,
            &mut self.vel.ear_l,
            target.ear_l,
            w_head,
            dt,
        );
        spring1(
            &mut cur.ear_r,
            &mut self.vel.ear_r,
            target.ear_r,
            w_head,
            dt,
        );
        spring1(
            &mut cur.gaze_x,
            &mut self.vel.gaze_x,
            target.gaze_x,
            w_gaze,
            dt,
        );
        spring1(
            &mut cur.gaze_y,
            &mut self.vel.gaze_y,
            target.gaze_y,
            w_gaze,
            dt,
        );
        spring1(
            &mut cur.gaze_screen_x,
            &mut self.vel.gaze_screen_x,
            target.gaze_screen_x,
            w_gaze,
            dt,
        );
        cur.gaze_screen_x = cur.gaze_screen_x.clamp(-1.0, 1.0);
        spring1(
            &mut cur.pupil_scale,
            &mut self.vel.pupil_scale,
            target.pupil_scale,
            w_gaze,
            dt,
        );
        spring1(
            &mut cur.tongue_out,
            &mut self.vel.tongue_out,
            target.tongue_out,
            w_head,
            dt,
        );
        spring1(
            &mut cur.mouth_open,
            &mut self.vel.mouth_open,
            target.mouth_open,
            w_head,
            dt,
        );
        cur.mouth_open = cur.mouth_open.clamp(0.0, 1.0);
        // 炸毛快起慢落：受惊瞬间紧跟头部刚度炸开，惊魂未定时缓缓顺毛。
        let w_puff = if target.fur_puff >= cur.fur_puff {
            w_head
        } else {
            4.0
        };
        spring1(
            &mut cur.fur_puff,
            &mut self.vel.fur_puff,
            target.fur_puff,
            w_puff,
            dt,
        );
        cur.fur_puff = cur.fur_puff.clamp(0.0, 1.0);
        spring1(
            &mut cur.hind_antenna,
            &mut self.vel.hind_antenna,
            target.hind_antenna,
            w_body,
            dt,
        );
        let step_yaw = |val: &mut f32, vel: &mut f32, tgt: f32, omega: f32| {
            spring1(val, vel, tgt, omega, dt);
            *val = val.clamp(-1.0, 1.0);
            if (*val - tgt).abs() < 0.002 && vel.abs() < 0.05 {
                *val = tgt;
                *vel = 0.0;
            }
        };
        step_yaw(
            &mut cur.facing_scale,
            &mut self.vel.facing_scale,
            target.facing_scale,
            w_body_turn,
        );
        step_yaw(
            &mut cur.head_yaw,
            &mut self.vel.head_yaw,
            target.head_yaw,
            w_head_turn,
        );
        step_yaw(
            &mut cur.tail_yaw,
            &mut self.vel.tail_yaw,
            target.tail_yaw,
            w_tail_turn,
        );

        // 眨眼、腮红、捂眼、舔毛相位与离散属性直接对齐目标，不拖泥带水。
        cur.eye_open = target.eye_open;
        cur.eye_l = target.eye_l;
        cur.eye_r = target.eye_r;
        cur.blush = target.blush;
        cur.lick_phase = target.lick_phase;
        cur.cover_eyes = target.cover_eyes;
        cur.cover_peek = target.cover_peek;
        cur.face_groom = target.face_groom;
        cur.ground_alpha = target.ground_alpha;
        cur.landing_dust = target.landing_dust;
        cur.landing_surface = target.landing_surface;
        cur.panic_run = target.panic_run;
        cur.dizzy = target.dizzy;
        cur.dizzy_phase = target.dizzy_phase;
        cur.emotion = target.emotion;
        cur.collar = target.collar;
        cur.flip = cur.facing_scale < 0.0;
        cur.prop = target.prop;
        cur.stage_prop = target.stage_prop;
        cur.physique = target.physique;

        self.current = Some(cur);
        cur
    }
}

/// 精确解析解临界阻尼弹簧（无超调、帧率无关）。
#[inline]
pub(super) fn spring1(x: &mut f32, v: &mut f32, target: f32, omega: f32, dt: f32) {
    let diff = *x - target;
    let exp = (-omega * dt).exp();
    let new_x = target + (diff + (*v + omega * diff) * dt) * exp;
    let new_v = (*v - omega * (*v + omega * diff) * dt) * exp;
    *x = if new_x.is_finite() { new_x } else { target };
    *v = if new_v.is_finite() { new_v } else { 0.0 };
}

#[inline]
pub(super) fn spring2(x: &mut [f32; 2], v: &mut [f32; 2], target: [f32; 2], omega: f32, dt: f32) {
    spring1(&mut x[0], &mut v[0], target[0], omega, dt);
    spring1(&mut x[1], &mut v[1], target[1], omega, dt);
}

/// 支持欠阻尼（`zeta < 1.0`）的半隐式阻尼弹簧，用于悬空布娃娃垂腿与物理尾巴摆荡。
#[inline]
pub(super) fn damped_spring1(
    x: &mut f32,
    v: &mut f32,
    target: f32,
    omega: f32,
    zeta: f32,
    dt: f32,
) {
    if zeta >= 0.99 {
        spring1(x, v, target, omega, dt);
        return;
    }
    let f = 1.0 + 2.0 * dt * zeta * omega;
    let oo = omega * omega;
    let hoo = dt * oo;
    let hhoo = dt * hoo;
    let det_inv = 1.0 / (f + hhoo);
    let new_x = (f * *x + dt * *v + hhoo * target) * det_inv;
    let new_v = (*v + hoo * (target - *x)) * det_inv;
    *x = if new_x.is_finite() { new_x } else { target };
    *v = if new_v.is_finite() { new_v } else { 0.0 };
}

#[inline]
pub(super) fn damped_spring2(
    x: &mut [f32; 2],
    v: &mut [f32; 2],
    target: [f32; 2],
    omega: f32,
    zeta: f32,
    dt: f32,
) {
    damped_spring1(&mut x[0], &mut v[0], target[0], omega, zeta, dt);
    damped_spring1(&mut x[1], &mut v[1], target[1], omega, zeta, dt);
}

#[cfg(test)]
mod nan_tests {
    use super::*;

    #[test]
    fn blender_ignores_non_finite_impulse_and_dt() {
        let mut b = RigBlender::new();
        let target = RigPose::default();
        let _ = b.step_with_forces(target, 16.0, [0.0, 0.0]);
        b.apply_impulse(f32::NAN, f32::INFINITY, f32::NEG_INFINITY);
        let out = b.step_with_forces(target, f32::NAN, [f32::NAN, 100.0]);
        assert!(out.head[0].is_finite() && out.head[1].is_finite());
        let out2 = b.step_with_forces(target, 16.0, [f32::NAN, f32::INFINITY]);
        assert!(out2.head[0].is_finite() && out2.pelvis[0].is_finite());
    }

    #[test]
    fn fur_puff_decays_slower_than_it_puffs_up() {
        let mut up = RigBlender::new();
        let flat = RigPose::default();
        let puffed = RigPose {
            fur_puff: 1.0,
            ..Default::default()
        };
        let _ = up.step_with_forces(flat, 16.0, [0.0, 0.0]);
        let mut up_val = 0.0;
        for _ in 0..15 {
            up_val = up.step_with_forces(puffed, 16.0, [0.0, 0.0]).fur_puff;
        }

        let mut down = RigBlender::new();
        let _ = down.step_with_forces(puffed, 16.0, [0.0, 0.0]);
        let mut down_val = 1.0;
        for _ in 0..15 {
            down_val = down.step_with_forces(flat, 16.0, [0.0, 0.0]).fur_puff;
        }
        assert!(up_val > 0.85, "炸毛上升应足够快：up_val={up_val}");
        assert!(
            down_val > 0.45,
            "顺毛回落应明显慢于炸毛：down_val={down_val}"
        );
        assert!(1.0 - down_val < up_val * 0.65);
    }
}
