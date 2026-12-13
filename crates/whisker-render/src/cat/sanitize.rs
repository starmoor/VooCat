//! 骨骼姿态有限值与合理区间收拢，防止非有限值或越界参数污染绘制路径。

use whisker_core::rig::RigPose;

pub(crate) fn finite_rig(mut r: RigPose) -> RigPose {
    let d = RigPose::default();
    let fix = |v: f32, def: f32| if v.is_finite() { v } else { def };
    let fix2 = |a: [f32; 2], def: [f32; 2]| {
        [
            fix(a[0], def[0]).clamp(-512.0, 512.0),
            fix(a[1], def[1]).clamp(-512.0, 512.0),
        ]
    };
    let wrap_phase = |v: f32, def: f32| {
        let v = fix(v, def);
        let tau = std::f32::consts::TAU;
        if v.abs() >= tau { v % tau } else { v }
    };
    r.pelvis = fix2(r.pelvis, d.pelvis);
    r.chest = fix2(r.chest, d.chest);
    r.neck = fix2(r.neck, d.neck);
    r.head = fix2(r.head, d.head);
    r.head_tilt = fix(r.head_tilt, d.head_tilt).clamp(-180.0, 180.0);
    r.body_squash = fix(r.body_squash, d.body_squash).clamp(0.5, 1.5);
    r.torso_belly_drop = fix(r.torso_belly_drop, d.torso_belly_drop).clamp(-512.0, 512.0);
    r.torso_back_arch = fix(r.torso_back_arch, d.torso_back_arch).clamp(-512.0, 512.0);
    r.spine_stretch = fix(r.spine_stretch, d.spine_stretch).clamp(-0.35, 1.0);
    r.limb_stretch = fix(r.limb_stretch, d.limb_stretch).clamp(0.0, 1.0);
    r.neck_stretch = fix(r.neck_stretch, d.neck_stretch).clamp(0.0, 1.0);
    r.sit_blend = fix(r.sit_blend, d.sit_blend).clamp(0.0, 1.0);
    r.lie_blend = fix(r.lie_blend, d.lie_blend).clamp(0.0, 1.0);
    for i in 0..4 {
        r.legs[i].hip = fix2(r.legs[i].hip, d.legs[i].hip);
        r.legs[i].knee = fix2(r.legs[i].knee, d.legs[i].knee);
        r.legs[i].paw = fix2(r.legs[i].paw, d.legs[i].paw);
        r.legs[i].width = fix(r.legs[i].width, d.legs[i].width).clamp(6.0, 26.0);
        r.legs[i].paw_spread = fix(r.legs[i].paw_spread, d.legs[i].paw_spread).clamp(0.0, 1.0);
        r.legs[i].pad_vis = fix(r.legs[i].pad_vis, d.legs[i].pad_vis).clamp(0.0, 1.0);
        r.tail[i] = fix2(r.tail[i], d.tail[i]);
    }
    r.ear_l = fix(r.ear_l, d.ear_l).clamp(-90.0, 90.0);
    r.ear_r = fix(r.ear_r, d.ear_r).clamp(-90.0, 90.0);
    r.eye_open = fix(r.eye_open, d.eye_open).clamp(0.0, 1.0);
    r.eye_l = fix(r.eye_l, d.eye_l).clamp(0.0, 1.0);
    r.eye_r = fix(r.eye_r, d.eye_r).clamp(0.0, 1.0);
    r.brow_press = fix(r.brow_press, d.brow_press).clamp(-1.0, 1.0);
    r.brow_tilt = fix(r.brow_tilt, d.brow_tilt).clamp(-1.0, 1.0);
    r.lower_lid = fix(r.lower_lid, d.lower_lid).clamp(0.0, 1.0);
    r.gaze_x = fix(r.gaze_x, d.gaze_x).clamp(-1.0, 1.0);
    r.gaze_y = fix(r.gaze_y, d.gaze_y).clamp(-1.0, 1.0);
    r.blush = fix(r.blush, d.blush).clamp(0.0, 1.0);
    r.pupil_scale = fix(r.pupil_scale, d.pupil_scale).clamp(0.28, 1.4);
    r.tongue_out = fix(r.tongue_out, d.tongue_out).clamp(0.0, 1.0);
    r.mouth_open = fix(r.mouth_open, d.mouth_open).clamp(0.0, 1.0);
    r.lick_phase = wrap_phase(r.lick_phase, d.lick_phase);
    r.fur_puff = fix(r.fur_puff, d.fur_puff).clamp(0.0, 1.0);
    r.cover_eyes = fix(r.cover_eyes, d.cover_eyes).clamp(0.0, 1.0);
    r.cover_peek = fix(r.cover_peek, d.cover_peek).clamp(0.0, 1.0);
    r.face_groom = fix(r.face_groom, d.face_groom).clamp(0.0, 1.0);
    r.hind_antenna = fix(r.hind_antenna, d.hind_antenna).clamp(0.0, 1.0);
    r.dangle = fix(r.dangle, d.dangle).clamp(0.0, 1.0);
    r.ground_alpha = fix(r.ground_alpha, d.ground_alpha).clamp(0.0, 1.0);
    r.landing_dust = fix(r.landing_dust, d.landing_dust).clamp(0.0, 1.0);
    r.panic_run = fix(r.panic_run, d.panic_run).clamp(0.0, 1.0);
    r.dizzy = fix(r.dizzy, d.dizzy).clamp(0.0, 1.0);
    r.dizzy_phase = wrap_phase(r.dizzy_phase, d.dizzy_phase);
    r.facing_scale = if r.facing_scale.is_finite() {
        r.facing_scale.clamp(-1.0, 1.0)
    } else if r.flip {
        -1.0
    } else {
        1.0
    };
    r.head_yaw = fix(r.head_yaw, r.facing_scale).clamp(-1.0, 1.0);
    r.tail_yaw = fix(r.tail_yaw, r.facing_scale).clamp(-1.0, 1.0);
    let default_screen_gaze = if r.facing_scale < 0.0 && r.hind_antenna <= 0.15 {
        -r.gaze_x
    } else {
        r.gaze_x
    };
    r.gaze_screen_x = fix(r.gaze_screen_x, default_screen_gaze).clamp(-1.0, 1.0);
    r.stage_prop = r.stage_prop.map(|sp| sp.sanitized());
    r.physique = r.physique.sanitized();
    r
}
