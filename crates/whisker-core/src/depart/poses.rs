//! 退出离场演出的三套主题（小木门、猫窝、瓦楞纸箱）逐帧姿态采样。

use std::f32::consts::{PI, TAU};

use super::*;

impl DepartState {
    pub(super) fn apply_door_pose(&self, pose: &mut Pose) {
        let e = self.elapsed_ms;
        if e < DOOR_OPEN_END_MS {
            let back = smoothstep((e as f32 / 260.0).clamp(0.0, 1.0));
            let hop = (back * PI).sin();
            pose.body_dx = -14.0 * back;
            pose.body_dy = -4.0 * hop;
            pose.body_tilt = -3.0 * hop;
            pose.head_tilt = 5.0 * back;
            pose.ear_l = 8.0 * hop;
            pose.ear_r = 8.0 * hop;
            pose.tail_lift = 14.0 + 6.0 * back;
            pose.tail_wag = (e as f32 * 0.012).sin() * 12.0;
            pose.leg_dx = [-4.0 * hop, 4.0 * hop, 3.0 * hop, -3.0 * hop];
            pose.leg_lift = [3.0 * hop, 0.0, 0.0, 2.5 * hop];
        } else if e < CAT_ENTER_END_MS {
            let u = (e - DOOR_OPEN_END_MS) as f32 / (CAT_ENTER_END_MS - DOOR_OPEN_END_MS) as f32;
            let walk_u = smoothstep(u);
            let cycle = u * 3.1 * TAU;
            let stride = 8.5;
            let s = cycle.sin();
            // 钻门时微微低头收耳、压低一点重心，整只猫从门楣下方轻巧穿过。
            let duck = smoothstep((u / 0.35).clamp(0.0, 1.0));
            pose.body_dx = -14.0 + walk_u * 170.0;
            pose.body_dy = 4.5 * duck - s.abs() * 2.8;
            pose.body_squash = 1.0 - 0.10 * duck;
            pose.spine_arch = 0.16 * duck;
            pose.body_tilt = 5.0 * duck;
            pose.head_dy = 9.0 * duck - s.abs() * 1.2;
            pose.head_tilt = 3.0 * s;
            pose.ear_l = -14.0 * duck;
            pose.ear_r = -14.0 * duck;
            pose.leg_dx = [stride * s, -stride * s, -stride * s, stride * s];
            pose.leg_lift = [
                s.max(0.0) * 5.0,
                (-s).max(0.0) * 5.0,
                (-s).max(0.0) * 4.5,
                s.max(0.0) * 4.5,
            ];
            pose.tail_lift = 16.0 - 4.0 * duck;
            pose.tail_wag = (cycle * 0.5).sin() * 14.0;
        } else {
            // 猫已完全进入门内（骨盆 X > DOOR_CAT_HIDDEN_PELVIS_X），渲染层跳过绘制猫体。
            pose.body_dx = 172.0;
            pose.tail_lift = 12.0;
        }
    }

    pub(super) fn apply_cat_bed_pose(&self, pose: &mut Pose) {
        let e = self.elapsed_ms;
        if e < BED_POP_IN_MS {
            let u = smoothstep((e as f32 / BED_POP_IN_MS as f32).clamp(0.0, 1.0));
            pose.body_dx = -8.0 * (1.0 - u);
            pose.head_tilt = 6.0 * u;
            pose.gaze_x = 0.35;
            pose.gaze_y = 0.45 * u;
            pose.tail_lift = 10.0;
            pose.tail_wag = (e as f32 * 0.01).sin() * 8.0;
        } else if e < BED_STEP_END_MS {
            let u = (e - BED_POP_IN_MS) as f32 / (BED_STEP_END_MS - BED_POP_IN_MS) as f32;
            let hop = (u * PI).sin();
            pose.body_dx = -10.0 * smoothstep(u);
            pose.body_dy = -5.5 * hop + 3.0 * u;
            pose.body_squash = 1.0 - 0.08 * u;
            pose.head_dy = 3.0 * u;
            pose.head_tilt = 5.0 * (1.0 - u);
            pose.gaze_x = 0.2 * (1.0 - u);
            pose.gaze_y = 0.55;
            pose.leg_dx = [5.0 * hop, -3.5 * hop, -4.0 * hop, 3.0 * hop];
            pose.leg_lift = [4.5 * hop, 0.0, 0.0, 3.5 * hop];
            pose.tail_lift = 8.0 * (1.0 - u);
        } else if e < BED_TUCK_END_MS {
            let u = (e - BED_STEP_END_MS) as f32 / (BED_TUCK_END_MS - BED_STEP_END_MS) as f32;
            let s = smoothstep(u);
            pose.mode = BodyMode::Lie;
            pose.emotion = Emotion::Sleepy;
            pose.body_dx = -10.0;
            pose.body_dy = 2.0 + 3.5 * s;
            pose.body_squash = 0.96 - 0.05 * s;
            pose.spine_arch = 0.14 * s;
            pose.head_dy = 2.0 + 3.5 * s;
            pose.head_tilt = 4.0 * s;
            pose.eye_open = (1.0 - s * 1.4).clamp(0.0, 1.0);
            pose.gaze_x = 0.0;
            pose.gaze_y = 0.35 * (1.0 - s);
            pose.blush = 0.55 * s;
            pose.tail_wag = (1.0 - s) * 6.0;
            pose.fur_puff = 0.22 * s;
        } else {
            // 猫已完全盖好小被子蜷在窝内，退场阶段由柔和收起的猫窝独自完成。
            pose.mode = BodyMode::Lie;
            pose.body_dx = 172.0;
            pose.eye_open = 0.0;
        }
    }

    pub(super) fn apply_cardboard_box_pose(&self, pose: &mut Pose) {
        let e = self.elapsed_ms;
        if e < BOX_OPEN_END_MS {
            // 纸箱弹出并掀盖时，猫退半步压低重心准备欢快跃入。
            let u = smoothstep((e as f32 / BOX_OPEN_END_MS as f32).clamp(0.0, 1.0));
            let crouch = smoothstep(((e.saturating_sub(140)) as f32 / 220.0).clamp(0.0, 1.0));
            pose.emotion = Emotion::Curious;
            pose.body_dx = -10.0 * u;
            pose.body_dy = 5.0 * crouch;
            pose.body_squash = 1.0 - 0.16 * crouch;
            pose.spine_arch = -0.18 * crouch;
            pose.body_tilt = 6.0 * crouch;
            pose.head_dy = 3.5 * crouch;
            pose.head_tilt = -5.0 * crouch;
            pose.ear_l = -10.0 * crouch;
            pose.ear_r = 10.0 * crouch;
            pose.gaze_x = 0.65;
            pose.gaze_y = -0.15 * crouch;
            pose.pupil_scale = 1.24;
            pose.tail_lift = 14.0;
            pose.tail_wag = (e as f32 * 0.018).sin() * 16.0;
        } else if e < BOX_DIVE_END_MS {
            // 纵身一跃划出小抛物线，轻巧落进纸箱内。
            let u = (e - BOX_OPEN_END_MS) as f32 / (BOX_DIVE_END_MS - BOX_OPEN_END_MS) as f32;
            let arc = (u * PI).sin();
            let drop = smoothstep(((u - 0.55) / 0.45).clamp(0.0, 1.0));
            pose.body_dx = -10.0 + smoothstep(u) * 26.0;
            pose.body_dy = -8.5 * arc + 22.0 * drop;
            pose.body_squash = 1.0 + 0.08 * arc - 0.16 * drop;
            pose.body_tilt = -12.0 * (1.0 - 2.0 * u);
            pose.head_dy = 8.0 * drop;
            pose.head_tilt = -6.0 * (1.0 - 1.8 * u);
            pose.ear_l = -12.0 * arc;
            pose.ear_r = 12.0 * arc;
            pose.leg_dx = [9.0 * arc, 7.5 * arc, -8.5 * arc, -7.0 * arc];
            pose.leg_lift = [8.5 * arc, 7.0 * arc, 5.0 * arc, 4.0 * arc];
            pose.paw_spread = 0.6 * arc;
            pose.tail_lift = 18.0 * arc + 6.0;
            pose.tail_wag = (u * TAU).sin() * 14.0;
            pose.gaze_x = 0.5;
            pose.gaze_y = 0.45 * drop;
        } else {
            // 猫已完全钻进纸箱，由前景纸箱合盖并收起。
            pose.body_dx = 172.0;
            pose.tail_lift = 8.0;
        }
    }
}
