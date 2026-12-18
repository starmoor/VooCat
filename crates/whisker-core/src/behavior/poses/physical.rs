//! 拖拽拎起（`Held`）与松手下落/着陆缓冲（`Drop`）物理姿态合成。

use super::*;

pub(super) fn apply_held(state: &BehaviorState, t: f32, second: bool, pose: &mut Pose) {
    if second {
        actions::apply_held_long(t, state.drag_shake_intensity(), pose);
        return;
    }
    pose.mode = BodyMode::Stand;
    pose.prop = Prop::None;
    pose.dangle = 1.0;
    pose.spine_arch = -0.18;
    pose.body_tilt = 0.0;
    pose.body_squash = 1.06;
    pose.body_dx = 0.0;
    pose.body_dy = 0.0;
    pose.head_dx = 0.0;
    pose.head_dy = -2.0;
    pose.head_tilt = 0.0;
    pose.head_dip = 0.0;
    pose.hind_antenna = 0.0;
    pose.tongue_out = 0.0;
    pose.leg_dx = [0.0; 4];
    pose.leg_lift = [0.0; 4];
    pose.paw_lift = [0.0; 2];
    let shake = state.drag_shake_intensity();
    pose.eye_open = 1.0;
    pose.ear_l = -14.0 - 12.0 * shake;
    pose.ear_r = 14.0 + 12.0 * shake;
    pose.paw_spread = (0.55 + 0.45 * shake).clamp(0.0, 1.0);
    pose.pupil_scale = 1.22 - 0.55 * shake;
    pose.fur_puff = (0.65 * shake).clamp(0.0, 0.75);
    pose.emotion = Emotion::Curious;
    pose.cover_eyes = 0.0;
    pose.cover_peek = 0.0;
}

pub(super) fn apply_drop(state: &BehaviorState, t: f32, pose: &mut Pose) {
    pose.mode = BodyMode::Stand;
    pose.prop = Prop::None;
    pose.head_dip = 0.0;
    pose.hind_antenna = 0.0;
    pose.tongue_out = 0.0;
    pose.cover_eyes = 0.0;
    pose.cover_peek = 0.0;
    if let ActionPayload::Drop {
        landing_ms: Some(ms),
        impact,
        ..
    } = state.runner.active.payload
    {
        let u = (ms as f32 / DROP_LANDING_MS as f32).clamp(0.0, 1.0);
        let cushion = (u * PI).sin() * impact.clamp(0.45, 1.0);
        pose.dangle = 0.0;
        pose.body_squash = 1.0 - 0.24 * cushion;
        pose.spine_stretch = -0.16 * cushion;
        pose.body_dy = 6.0 * cushion;
        pose.spine_arch = 0.24 * cushion;
        pose.head_dy = 4.5 * cushion;
        pose.ear_l = -10.0 * cushion;
        pose.ear_r = 10.0 * cushion;
        pose.tail_lift = 12.0 * cushion;
        pose.paw_spread = 0.55 * cushion;
    } else {
        // 松手下落：立刻退出松垮布娃娃态，四肢主动前后外展张爪准备着陆，尾巴高举高频摆动找平衡。
        let balance = (t * 14.0).sin();
        let rudder = (t * 22.0).sin();
        pose.dangle = 0.0;
        pose.spine_arch = 0.22;
        pose.body_squash = 0.98;
        pose.body_tilt = 7.0 + balance * 3.5;
        pose.body_dy = -2.0;
        pose.head_dy = -1.0;
        pose.head_tilt = 4.0 - balance * 2.0;
        pose.gaze_y = 0.72;
        pose.leg_dx = [14.0, 11.5, -13.5, -11.0];
        pose.leg_lift = [2.5, 4.0, 5.5, 7.0];
        pose.limb_stretch = 0.45;
        pose.paw_spread = 0.92;
        pose.tail_lift = 36.0;
        pose.tail_wag = rudder * 48.0;
        pose.eye_open = 1.0;
        pose.ear_l = -18.0;
        pose.ear_r = 18.0;
        pose.pupil_scale = 1.28;
        pose.emotion = Emotion::Curious;
        pose.ground_alpha = 0.0;
        pose.landing_dust = 0.0;
    }
}
