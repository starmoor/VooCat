//! 高频复合行为的帧姿态合成辅助（扑跃、伸懒腰、舔毛、打哈欠、踩奶与下跳视差测距）。

use super::{
    state::{PouncePhase, PounceState},
    *,
};

pub(super) fn apply_pounce(t: f32, pounce: Option<&PounceState>, pose: &mut Pose) {
    pose.mode = BodyMode::Stand;
    // 优先使用实时物理阶段进度；无负载预览采样（`ActionPayload::None`）回退按总时长比例。
    let k = if let Some(p) = pounce {
        match p.phase {
            PouncePhase::Anticipation => ((p.phase_ms as f32 / 260.0).clamp(0.0, 1.0)) * 0.36,
            PouncePhase::Flight => 0.36 + ((p.phase_ms as f32 / 380.0).clamp(0.0, 1.0)) * 0.40,
            PouncePhase::Landing => 0.76 + ((p.phase_ms as f32 / 160.0).clamp(0.0, 1.0)) * 0.24,
        }
    } else {
        (t * 1000.0 / POUNCE_MS as f32).clamp(0.0, 1.0)
    };
    let (puff, spread) = if k < 0.36 {
        // 1. 低伏压身 + 扭屁股蓄力（butt wiggle）准备起跳
        let u = k / 0.36;
        let s = smoothstep(u);
        let w = (u * PI * 5.0).sin() * (0.25 + 0.75 * u);
        pose.body_squash = 1.0 - 0.21 * s;
        pose.body_dx = 1.5 * s + w * 2.0;
        pose.body_dy = 7.5 * s;
        pose.spine_arch = -0.45 * s;
        pose.body_tilt = 10.0 * s;
        (pose.head_dx, pose.head_dy, pose.head_tilt) = (0.5 * s, 9.0 * s, -6.0 * s);
        (pose.ear_l, pose.ear_r) = (-18.0 * s, -15.0 * s);
        pose.leg_dx = [-5.0 * s, -4.5 * s, -7.5 * s + w * 1.4, -7.0 * s - w * 1.4];
        pose.leg_lift = [0.0, 0.0, w.abs() * 1.6 * s, w.abs() * 1.6 * s];
        (pose.tail_lift, pose.tail_wag) = (-3.0 * s, w * 28.0);
        (pose.gaze_x, pose.gaze_y) = (
            geom::local_to_pose_gaze_x(0.65 * s, pose.flip, 0.0),
            0.25 * s,
        );
        (0.40 * s, 0.35 * s)
    } else if k < 0.76 {
        // 2. 腾空舒展前扑：四爪明显离地，前爪前伸抓扑、后腿后蹬收高
        let u = (k - 0.36) / 0.40;
        let a = (u * PI).sin().max(0.0);
        let pre = 1.0 - smoothstep((u / 0.25).clamp(0.0, 1.0));
        let fl = 20.0 + 3.5 * (1.0 - u);
        pose.body_squash = 0.79 * pre + (1.0 - 0.04 * a) * (1.0 - pre);
        if pounce.is_some() {
            pose.spine_stretch = 0.72 * a;
            pose.limb_stretch = 0.78 * a;
            pose.neck_stretch = 0.45 * a;
        }
        pose.body_dx = 1.5 - 2.5 * a;
        pose.body_dy = 7.5 * pre - 16.0 * a;
        pose.spine_arch = -0.45 * pre - 0.14 * a;
        pose.body_tilt = 10.0 * pre + (-10.0 + 22.0 * u) * a.powf(0.45);
        pose.head_dx = 0.5 * pre + 1.5 * a;
        pose.head_dy = 9.0 * pre + 7.5 * a;
        pose.head_tilt = -6.0 * pre + (-4.0 + 8.0 * u) * a;
        (pose.ear_l, pose.ear_r) = (-20.0, -16.0);
        pose.leg_dx = [
            -5.0 * pre + 20.0 * a,
            -4.5 * pre + 16.5 * a,
            -7.5 * pre - 17.0 * a,
            -7.0 * pre - 14.0 * a,
        ];
        pose.leg_lift = [fl * a, (fl - 1.5) * a, 17.5 * a, 16.0 * a];
        (pose.tail_lift, pose.tail_wag) = (-3.0 * pre + 14.0 * a, 16.0 * (1.0 - 2.0 * u));
        pose.gaze_x = geom::local_to_pose_gaze_x(0.72, pose.flip, 0.0);
        pose.gaze_y = 0.35 + 0.25 * u;
        (0.50, 0.95)
    } else {
        // 3. 落地压扁缓冲再回弹
        let u = (k - 0.76) / 0.24;
        let (c, r) = ((u * PI).sin().max(0.0), 1.0 - smoothstep(u));
        (pose.body_squash, pose.body_dx, pose.body_dy) = (1.0 - 0.22 * c, 1.5 * r, 6.5 * c);
        (pose.spine_arch, pose.body_tilt) = (0.30 * c, 7.5 * c);
        (pose.head_dx, pose.head_dy, pose.head_tilt) = (1.5 * c, 6.5 * c, 4.0 * c);
        (pose.ear_l, pose.ear_r, pose.tail_lift) = (-10.0 * c, -8.0 * c, 10.0 * c);
        pose.leg_dx = [5.0 * r, 4.0 * r, -3.5 * r, -3.0 * r];
        (0.58 * r, 0.75 * r)
    };
    (pose.eye_open, pose.pupil_scale) = (1.0, 1.35);
    (pose.fur_puff, pose.paw_spread) = (puff, spread);
}

/// 将 `PoseVariant` 采样结果合入当前行为姿态，保留朝向、项圈与本地视线镜像映射。
pub(super) fn apply_variant(variant: crate::pose::PoseVariant, t: f32, pose: &mut Pose) {
    let flip = pose.flip;
    let collar = pose.collar;
    let mut v = crate::pose::sample_pose_variant(variant, t);
    v.flip = flip;
    v.collar = collar;
    if v.gaze_x != 0.0 {
        v.gaze_x = geom::local_to_pose_gaze_x(v.gaze_x, flip, 0.0);
    }
    *pose = v;
}

/// 被拎起第二变体（拉长面条猫）：保持高悬空无地面影，并叠加拖拽晃动响应。
pub(super) fn apply_held_long(t: f32, shake: f32, pose: &mut Pose) {
    apply_variant(crate::pose::PoseVariant::HeldLong, t, pose);
    let shake = if shake.is_finite() {
        shake.clamp(0.0, 1.0)
    } else {
        0.0
    };
    pose.ear_l -= 10.0 * shake;
    pose.ear_r += 10.0 * shake;
    pose.paw_spread = (pose.paw_spread + 0.6 * shake).clamp(0.0, 1.0);
    pose.fur_puff = (pose.fur_puff + 0.45 * shake).clamp(0.0, 0.75);
    pose.ground_alpha = 0.0;
    pose.landing_dust = 0.0;
    pose.cover_eyes = 0.0;
    pose.cover_peek = 0.0;
}

pub(super) fn apply_stretch(t: f32, use_second: bool, pose: &mut Pose) {
    if use_second {
        apply_variant(crate::pose::PoseVariant::StretchBow, t, pose);
        return;
    }
    pose.mode = BodyMode::Stand;
    // 三段式经典猫咪瑜伽伸懒腰：前俯塌腰 -> 颤抖抻直绽开脚趾 -> 经典大弓背回弹。
    let k = (t * 1000.0 / STRETCH_MS as f32).clamp(0.0, 1.0);
    if k < 0.35 {
        let s = smoothstep(k / 0.35);
        pose.spine_arch = -0.68 * s;
        pose.body_tilt = 13.0 * s;
        pose.body_squash = 1.0 + 0.24 * s;
        pose.body_dy = 7.0 * s;
        pose.head_dx = 5.0 * s;
        pose.head_dy = 12.0 * s;
        pose.head_tilt = -8.0 * s;
        pose.leg_dx = [11.5 * s, 11.0 * s, -3.0 * s, -3.0 * s];
        pose.tail_lift = 16.0 * s;
        pose.tail_wag = 18.0 * s;
        pose.eye_open = 1.0 - 0.72 * s;
        pose.paw_spread = 0.95 * s;
    } else if k < 0.72 {
        let tremble = (t * 38.0).sin() * 0.7;
        pose.spine_arch = -0.68;
        pose.body_tilt = 13.0;
        pose.body_squash = 1.24;
        pose.body_dy = 7.0 + tremble * 0.5;
        pose.body_dx = tremble;
        pose.head_dx = 5.0;
        pose.head_dy = 12.0 + tremble * 0.4;
        pose.head_tilt = -8.0;
        pose.leg_dx = [11.5, 11.0, -3.0, -3.0];
        pose.tail_lift = 18.0;
        pose.tail_wag = 22.0 + tremble * 3.0;
        pose.eye_open = 0.22;
        pose.paw_spread = 1.0;
    } else {
        // 后段经典向上大弓背，再柔和回正
        let u = (k - 0.72) / 0.28;
        let arch_bell = (u * PI).sin();
        let back = 1.0 - smoothstep(u);
        pose.spine_arch = -0.68 * back + 0.58 * arch_bell;
        pose.body_tilt = 13.0 * back - 5.0 * arch_bell;
        pose.body_squash = 1.0 + 0.24 * back - 0.14 * arch_bell;
        pose.body_dy = 7.0 * back - 3.5 * arch_bell;
        pose.head_dx = 5.0 * back;
        pose.head_dy = 12.0 * back;
        pose.head_tilt = -8.0 * back + 4.0 * arch_bell;
        pose.leg_dx = [11.5 * back, 11.0 * back, -3.0 * back, -3.0 * back];
        pose.tail_lift = 18.0 * back + 12.0 * arch_bell;
        pose.tail_wag = 20.0 * back;
        pose.eye_open = 0.22 + 0.78 * u;
        pose.paw_spread = 1.0 * back;
    }
    pose.fur_puff = 0.3;
}

pub(super) fn apply_knead(t: f32, phase: f32, use_second: bool, pose: &mut Pose) {
    if use_second {
        apply_variant(crate::pose::PoseVariant::KneadBliss, t, pose);
        return;
    }
    pose.mode = BodyMode::Sit;
    pose.prop = Prop::Blanket;
    // 慢节奏柔和踩奶：双爪交替轻抬轻按、按压爪肉垫微张、满足眯眼微晃脑袋。
    let near_wave = phase.sin();
    let far_wave = (phase + PI).sin();
    let near_lift = near_wave.max(0.0) * 3.8;
    let far_lift = far_wave.max(0.0) * 3.8;
    let press = (-near_wave).max(0.0).max((-far_wave).max(0.0));
    pose.emotion = Emotion::Happy;
    pose.eye_open = 0.22 + 0.04 * (t * 1.1).sin();
    pose.blush = 0.48;
    pose.gaze_x = 0.0;
    pose.gaze_y = 0.36;
    pose.paw_lift = [near_lift, far_lift];
    pose.paw_spread = 0.25 + 0.42 * press;
    pose.spine_arch = 0.09 + 0.05 * press;
    pose.body_tilt = 2.6 + 1.4 * press;
    pose.body_squash = 1.0 - 0.045 * press;
    pose.body_dy = 1.5 * press;
    pose.head_dy = 2.4 + 1.8 * press;
    pose.head_tilt = (phase * 0.5).sin() * 4.5;
    pose.ear_l = -6.0 + (phase * 0.5).sin() * 2.0;
    pose.ear_r = 4.0 - (phase * 0.5).sin() * 2.0;
    pose.tail_wag = (t * 1.4).sin() * 9.0;
    pose.tail_lift = 3.0 + (t * 0.9).sin() * 2.5;
}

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

pub(super) fn apply_groom(t: f32, total_s: f32, style: GroomStyle, pose: &mut Pose) {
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

pub(super) fn apply_yawn(t: f32, use_second: bool, pose: &mut Pose) {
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
pub(super) fn apply_jump_down_parallax(j: &JumpState, pose: &mut Pose) {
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
