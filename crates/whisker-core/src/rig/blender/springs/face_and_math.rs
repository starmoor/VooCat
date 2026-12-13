//! `RigBlender` 的面部/朝向通道积分与基础临界/欠阻尼弹簧数学。

use super::super::super::RigPose;
use super::{RigVel, SpringGains};

pub(in crate::rig::blender) fn integrate_face_and_yaw(
    cur: &mut RigPose,
    vel: &mut RigVel,
    target: &RigPose,
    g: SpringGains,
    dt: f32,
) {
    let w_gaze = 26.0;
    let w_head_turn = 17.0;
    let w_body_turn = 12.5;
    let w_tail_turn = 8.5;

    spring1(&mut cur.ear_l, &mut vel.ear_l, target.ear_l, g.w_head, dt);
    spring1(&mut cur.ear_r, &mut vel.ear_r, target.ear_r, g.w_head, dt);
    spring1(&mut cur.gaze_x, &mut vel.gaze_x, target.gaze_x, w_gaze, dt);
    spring1(&mut cur.gaze_y, &mut vel.gaze_y, target.gaze_y, w_gaze, dt);
    spring1(
        &mut cur.gaze_screen_x,
        &mut vel.gaze_screen_x,
        target.gaze_screen_x,
        w_gaze,
        dt,
    );
    cur.gaze_screen_x = cur.gaze_screen_x.clamp(-1.0, 1.0);
    spring1(
        &mut cur.pupil_scale,
        &mut vel.pupil_scale,
        target.pupil_scale,
        w_gaze,
        dt,
    );
    spring1(
        &mut cur.tongue_out,
        &mut vel.tongue_out,
        target.tongue_out,
        g.w_head,
        dt,
    );
    spring1(
        &mut cur.mouth_open,
        &mut vel.mouth_open,
        target.mouth_open,
        g.w_head,
        dt,
    );
    cur.mouth_open = cur.mouth_open.clamp(0.0, 1.0);
    // 炸毛快起慢落：受惊瞬间紧跟头部刚度炸开，惊魂未定时缓缓顺毛。
    let w_puff = if target.fur_puff >= cur.fur_puff {
        g.w_head
    } else {
        4.0
    };
    spring1(
        &mut cur.fur_puff,
        &mut vel.fur_puff,
        target.fur_puff,
        w_puff,
        dt,
    );
    cur.fur_puff = cur.fur_puff.clamp(0.0, 1.0);
    spring1(
        &mut cur.hind_antenna,
        &mut vel.hind_antenna,
        target.hind_antenna,
        g.w_body,
        dt,
    );
    let step_yaw = |val: &mut f32, v: &mut f32, tgt: f32, omega: f32| {
        spring1(val, v, tgt, omega, dt);
        *val = val.clamp(-1.0, 1.0);
        if (*val - tgt).abs() < 0.002 && v.abs() < 0.05 {
            *val = tgt;
            *v = 0.0;
        }
    };
    step_yaw(
        &mut cur.facing_scale,
        &mut vel.facing_scale,
        target.facing_scale,
        w_body_turn,
    );
    step_yaw(
        &mut cur.head_yaw,
        &mut vel.head_yaw,
        target.head_yaw,
        w_head_turn,
    );
    step_yaw(
        &mut cur.tail_yaw,
        &mut vel.tail_yaw,
        target.tail_yaw,
        w_tail_turn,
    );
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
fn damped_spring1(x: &mut f32, v: &mut f32, target: f32, omega: f32, zeta: f32, dt: f32) {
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
