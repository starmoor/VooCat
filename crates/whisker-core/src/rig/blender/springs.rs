//! `RigBlender` 的关节速度状态、刚度参数与临界/欠阻尼弹簧积分器。
//! 子模块导航：面部朝向积分与基础弹簧数学 `face_and_math`。

mod face_and_math;
pub(super) use face_and_math::integrate_face_and_yaw;
use face_and_math::{damped_spring2, spring1, spring2};

use super::super::RigPose;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct LegVel {
    pub(super) hip: [f32; 2],
    pub(super) knee: [f32; 2],
    pub(super) paw: [f32; 2],
    pub(super) width: f32,
    pub(super) paw_spread: f32,
    pub(super) pad_vis: f32,
}

/// 弹簧阻尼速度状态，与 `RigPose` 连续字段一一对应。
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct RigVel {
    pub(super) pelvis: [f32; 2],
    pub(super) chest: [f32; 2],
    pub(super) neck: [f32; 2],
    pub(super) head: [f32; 2],
    pub(super) head_tilt: f32,
    pub(super) body_squash: f32,
    pub(super) torso_belly_drop: f32,
    pub(super) torso_back_arch: f32,
    pub(super) spine_stretch: f32,
    pub(super) limb_stretch: f32,
    pub(super) neck_stretch: f32,
    pub(super) sit_blend: f32,
    pub(super) lie_blend: f32,
    pub(super) dangle: f32,
    pub(super) legs: [LegVel; 4],
    pub(super) tail: [[f32; 2]; 4],
    pub(super) ear_l: f32,
    pub(super) ear_r: f32,
    pub(super) gaze_x: f32,
    pub(super) gaze_y: f32,
    pub(super) gaze_screen_x: f32,
    pub(super) pupil_scale: f32,
    pub(super) tongue_out: f32,
    pub(super) mouth_open: f32,
    pub(super) fur_puff: f32,
    pub(super) hind_antenna: f32,
    pub(super) facing_scale: f32,
    pub(super) head_yaw: f32,
    pub(super) tail_yaw: f32,
}

#[derive(Clone, Copy)]
pub(super) struct SpringGains {
    pub(super) w_body: f32,
    pub(super) zeta_pelvis: f32,
    pub(super) w_head: f32,
    pub(super) w_limb: f32,
    pub(super) zeta_limb: f32,
    /// 四肢分级链式参数：前肢（`legs[0..2]`）与后肢（`legs[2..4]`）的膝/爪刚度与阻尼。
    pub(super) front_knee: (f32, f32),
    pub(super) front_paw: (f32, f32),
    pub(super) hind_knee: (f32, f32),
    pub(super) hind_paw: (f32, f32),
    /// 尾巴三节（`tail[1..4]`）逐级递减的刚度与阻尼 `(omega, zeta)`。
    pub(super) tail_chain: [(f32, f32); 3],
    pub(super) dangling: bool,
}

pub(super) fn integrate_body_and_limbs(
    cur: &mut RigPose,
    vel: &mut RigVel,
    target: &RigPose,
    g: SpringGains,
    dt: f32,
) {
    damped_spring2(
        &mut cur.pelvis,
        &mut vel.pelvis,
        target.pelvis,
        g.w_body,
        g.zeta_pelvis,
        dt,
    );
    spring2(&mut cur.chest, &mut vel.chest, target.chest, g.w_body, dt);
    spring2(&mut cur.neck, &mut vel.neck, target.neck, g.w_head, dt);
    spring2(&mut cur.head, &mut vel.head, target.head, g.w_head, dt);
    spring1(
        &mut cur.head_tilt,
        &mut vel.head_tilt,
        target.head_tilt,
        g.w_head,
        dt,
    );
    spring1(
        &mut cur.body_squash,
        &mut vel.body_squash,
        target.body_squash,
        g.w_body,
        dt,
    );
    spring1(
        &mut cur.torso_belly_drop,
        &mut vel.torso_belly_drop,
        target.torso_belly_drop,
        g.w_body,
        dt,
    );
    spring1(
        &mut cur.torso_back_arch,
        &mut vel.torso_back_arch,
        target.torso_back_arch,
        g.w_body,
        dt,
    );
    spring1(
        &mut cur.spine_stretch,
        &mut vel.spine_stretch,
        target.spine_stretch,
        g.w_body,
        dt,
    );
    cur.spine_stretch = cur.spine_stretch.clamp(-0.35, 1.0);
    spring1(
        &mut cur.limb_stretch,
        &mut vel.limb_stretch,
        target.limb_stretch,
        g.w_limb,
        dt,
    );
    cur.limb_stretch = cur.limb_stretch.clamp(0.0, 1.0);
    spring1(
        &mut cur.neck_stretch,
        &mut vel.neck_stretch,
        target.neck_stretch,
        g.w_head,
        dt,
    );
    cur.neck_stretch = cur.neck_stretch.clamp(0.0, 1.0);
    spring1(
        &mut cur.sit_blend,
        &mut vel.sit_blend,
        target.sit_blend,
        g.w_body,
        dt,
    );
    spring1(
        &mut cur.lie_blend,
        &mut vel.lie_blend,
        target.lie_blend,
        g.w_body,
        dt,
    );
    spring1(&mut cur.dangle, &mut vel.dangle, target.dangle, 16.0, dt);

    for i in 0..4 {
        let is_front = i < 2;
        let (kw, kz) = if is_front { g.front_knee } else { g.hind_knee };
        let (pw, pz) = if is_front { g.front_paw } else { g.hind_paw };
        let v = &mut vel.legs[i];
        spring2(
            &mut cur.legs[i].hip,
            &mut v.hip,
            target.legs[i].hip,
            g.w_body,
            dt,
        );
        damped_spring2(
            &mut cur.legs[i].knee,
            &mut v.knee,
            target.legs[i].knee,
            kw,
            kz,
            dt,
        );
        damped_spring2(
            &mut cur.legs[i].paw,
            &mut v.paw,
            target.legs[i].paw,
            pw,
            pz,
            dt,
        );
        // 悬空强甩时做极限位移钳制，既保留大幅布娃娃摆荡又防止关节拉断脱节。
        if g.dangling {
            clamp_offset(
                &mut cur.legs[i].knee,
                &mut v.knee,
                target.legs[i].knee,
                34.0,
            );
            clamp_offset(&mut cur.legs[i].paw, &mut v.paw, target.legs[i].paw, 52.0);
        }
        spring1(
            &mut cur.legs[i].width,
            &mut v.width,
            target.legs[i].width,
            g.w_body,
            dt,
        );
        spring1(
            &mut cur.legs[i].paw_spread,
            &mut v.paw_spread,
            target.legs[i].paw_spread,
            g.w_head,
            dt,
        );
        spring1(
            &mut cur.legs[i].pad_vis,
            &mut v.pad_vis,
            target.legs[i].pad_vis,
            g.w_head,
            dt,
        );
    }
    for i in 0..4 {
        if i == 0 {
            spring2(
                &mut cur.tail[0],
                &mut vel.tail[0],
                target.tail[0],
                g.w_body,
                dt,
            );
        } else {
            let (tw, tz) = g.tail_chain[i - 1];
            damped_spring2(
                &mut cur.tail[i],
                &mut vel.tail[i],
                target.tail[i],
                tw,
                tz,
                dt,
            );
            if g.dangling {
                let max_off = 22.0 + (i as f32) * 16.0;
                clamp_offset(&mut cur.tail[i], &mut vel.tail[i], target.tail[i], max_off);
            }
        }
    }
    let _ = g.zeta_limb;
}

/// 限制关节偏离目标点的最大距离，避免强加速度脉冲下关节脱节或飞出画布。
#[inline]
fn clamp_offset(pt: &mut [f32; 2], v: &mut [f32; 2], target: [f32; 2], max_dist: f32) {
    let dx = pt[0] - target[0];
    let dy = pt[1] - target[1];
    let d = dx.hypot(dy);
    if d > max_dist && d.is_finite() {
        let s = max_dist / d;
        pt[0] = target[0] + dx * s;
        pt[1] = target[1] + dy * s;
        // 碰到边界时温和卸去法向外冲速度，避免回弹抖动
        let nx = dx / d;
        let ny = dy / d;
        let vn = v[0] * nx + v[1] * ny;
        if vn > 0.0 {
            v[0] -= vn * nx * 0.6;
            v[1] -= vn * ny * 0.6;
        }
    }
}
