//! 舔毛、打哈欠与高处下跳视差测距的帧姿态合成辅助。

use super::{
    GroomStyle, JumpPhase, JumpState, PI, Pose, TAU, YAWN_MS, apply_variant, geom, smoothstep,
};

pub(in crate::behavior) fn groom_fade_weight(t: f32, total_s: f32) -> f32 {
    let fade_in = (t / 0.45).clamp(0.0, 1.0);
    let fade_out = ((total_s - t) / 0.45).clamp(0.0, 1.0);
    fade_in.min(fade_out)
}

pub(in crate::behavior) fn groom_hind_antenna(t: f32, total_s: f32) -> f32 {
    let w = groom_fade_weight(t, total_s);
    let (_, _, _, _, _, _, leg_push, _) = crate::pose::groom_lick_cycle(t, 1.35, 0.15, false);
    ((0.94 + leg_push * 0.05) * w).clamp(0.0, 1.0)
}

pub(in crate::behavior::poses) fn apply_groom(
    t: f32,
    total_s: f32,
    style: GroomStyle,
    pose: &mut Pose,
) {
    let w = groom_fade_weight(t, total_s);
    match style {
        GroomStyle::HindLeg => {
            let (dip, hdx, hdy, tilt, tongue, lick_p, leg_push, eye_open) =
                crate::pose::groom_lick_cycle(t, 1.35, 0.15, false);
            pose.hind_antenna = ((0.94 + leg_push * 0.05) * w).clamp(0.0, 1.0);
            pose.paw_spread = 0.85 * w;
            pose.head_dip = dip * w;
            pose.head_dx = hdx * w;
            pose.head_dy = hdy * w;
            pose.head_tilt = tilt * w;
            pose.tongue_out = tongue * w;
            pose.lick_phase = lick_p;
            pose.eye_open = pose.eye_open * (1.0 - w) + eye_open * w;
            if w > 0.2 {
                pose.gaze_x = -0.92;
                pose.gaze_y = 0.92;
            }
            pose.ear_l = -12.5 * w;
            pose.ear_r = 8.0 * w;
            pose.fur_puff = 0.30 * w;
        }
        GroomStyle::FacePaw => {
            // 抹脸舔爪：周期约 1.4s，前半抬近侧前爪到嘴边舔拭，后半绕过耳畔顺脸颊抹下。
            let cycle = (t * TAU / 1.4).rem_euclid(TAU);
            let licking = cycle < PI;
            let wave = if licking { cycle.sin().max(0.0) } else { 0.0 };
            let squint = if licking {
                0.0
            } else {
                (cycle - PI).sin().max(0.0)
            };
            pose.face_groom = w;
            pose.paw_spread = (0.35 + 0.30 * wave) * w;
            pose.head_dip = (0.18 + 0.14 * wave + 0.16 * squint) * w;
            pose.head_dx = (1.5 - 2.2 * squint) * w;
            pose.head_dy = (2.0 + 1.8 * wave + 2.4 * squint) * w;
            pose.head_tilt = (-9.0 * wave + 13.0 * squint) * w;
            pose.tongue_out = 0.82 * wave * w;
            pose.lick_phase = cycle;
            pose.spine_arch = 0.12 * w;
            pose.eye_open = pose.eye_open * (1.0 - w) + (0.48 - 0.12 * wave - 0.36 * squint) * w;
            pose.eye_l = 1.0 - 0.85 * squint * w;
            pose.eye_r = 1.0 - 0.45 * squint * w;
            if w > 0.2 {
                pose.gaze_x = geom::local_to_pose_gaze_x(-0.62, pose.flip, 0.0);
                pose.gaze_y = 0.82;
            }
            pose.ear_l = (-8.0 - 10.0 * squint) * w;
            pose.ear_r = 6.0 * w;
            pose.tail_wag = (t * 1.8).sin() * 9.0;
            pose.fur_puff = 0.22 * w;
        }
    }
}

pub(in crate::behavior::poses) fn apply_yawn(t: f32, use_second: bool, pose: &mut Pose) {
    if use_second {
        apply_variant(crate::pose::PoseVariant::YawnBig, t, pose);
        return;
    }
    let k = (t * 1000.0 / YAWN_MS as f32).clamp(0.0, 1.0);
    let (env, tremble, extra_open) = if k < 0.30 {
        (smoothstep(k / 0.30), 0.0, 0.0)
    } else if k < 0.72 {
        let mid = ((k - 0.30) / 0.42 * PI).sin();
        (1.0, (t * 30.0).sin() * 0.6 * mid, 0.12 * mid)
    } else {
        (1.0 - smoothstep((k - 0.72) / 0.28), 0.0, 0.0)
    };
    pose.body_squash = 1.0 + 0.04 * env;
    pose.spine_arch = 0.16 * env;
    pose.head_dy = 1.6 * env + tremble * 0.35;
    pose.head_tilt = -7.0 * env + tremble;
    pose.ear_l = -14.0 * env;
    pose.ear_r = 14.0 * env;
    pose.eye_open = 1.0 - 0.92 * env;
    pose.tongue_out = 0.0;
    pose.mouth_open = (0.88 * env + extra_open).clamp(0.0, 1.0);
    pose.paw_spread = 0.35 * env;
    pose.tail_lift = 8.0 * env;
    pose.fur_puff = 0.22 * env;
}

/// `ID-39` 真猫写生：高处下跳蓄力前克制的「头部上下微摆视差测距」与盯落点细节。
/// 仅作用于 `JumpKind::JumpDown` 的 `Anticipation` 阶段，起跳收尾段平滑收敛避免抖动，且不影响上跳/平跳。
pub(in crate::behavior::poses) fn apply_jump_down_parallax(j: &JumpState, pose: &mut Pose) {
    if j.phase != JumpPhase::Anticipation || j.plan.kind != crate::terrain::JumpKind::JumpDown {
        return;
    }
    let u = (j.phase_ms as f32 / j.phase_dur_ms.max(1) as f32).clamp(0.0, 1.0);
    let peer_env = smoothstep((u / 0.18).clamp(0.0, 1.0));
    let lock_out = 1.0 - smoothstep(((u - 0.78) / 0.18).clamp(0.0, 1.0));
    let bob_env = peer_env * lock_out;
    let wave = u * 2.0 * TAU;
    let bob = wave.sin();
    // 卡通猫头偏大，测距微摆幅度保持克制（±1.8px 纵移、±2.8° 俯仰）。
    pose.head_dx += 1.4 * peer_env + 0.7 * wave.cos() * bob_env;
    pose.head_dy += 1.6 * peer_env + 1.8 * bob * bob_env;
    pose.head_tilt += 5.5 * peer_env + 2.8 * bob * bob_env;
    pose.ear_l += 4.0 * peer_env;
    pose.ear_r += 4.0 * peer_env;
    pose.gaze_x = 0.55;
    pose.gaze_y = (0.72 + 0.12 * bob * bob_env).clamp(0.0, 1.0);
    pose.pupil_scale = 1.22;
}
