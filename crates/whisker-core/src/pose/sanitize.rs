//! `Pose` 有限值净化、越界夹取与竖腿舔毛节律生成器。

use super::Pose;

impl Pose {
    /// 把越界参数收回合法范围，动画与 mod 给的数都先过这一关。
    pub fn sanitized(mut self) -> Pose {
        // 非有限数会把整条路径变成画不出来，先逐个字段换回默认值，再做范围收拢。
        let fallback = Pose::default();
        let fix = |v: f32, d: f32| if v.is_finite() { v } else { d };
        let fix4 = |a: [f32; 4], d: [f32; 4]| std::array::from_fn(|i| fix(a[i], d[i]));
        let fix2 = |a: [f32; 2], d: [f32; 2]| std::array::from_fn(|i| fix(a[i], d[i]));
        self.body_dx = fix(self.body_dx, fallback.body_dx);
        self.body_dy = fix(self.body_dy, fallback.body_dy);
        self.body_squash = fix(self.body_squash, fallback.body_squash);
        self.head_dx = fix(self.head_dx, fallback.head_dx);
        self.head_dy = fix(self.head_dy, fallback.head_dy);
        self.head_tilt = fix(self.head_tilt, fallback.head_tilt);
        self.ear_l = fix(self.ear_l, fallback.ear_l);
        self.ear_r = fix(self.ear_r, fallback.ear_r);
        self.eye_open = fix(self.eye_open, fallback.eye_open);
        self.eye_l = fix(self.eye_l, fallback.eye_l);
        self.eye_r = fix(self.eye_r, fallback.eye_r);
        self.brow_press = fix(self.brow_press, fallback.brow_press);
        self.brow_tilt = fix(self.brow_tilt, fallback.brow_tilt);
        self.lower_lid = fix(self.lower_lid, fallback.lower_lid);
        self.gaze_x = fix(self.gaze_x, fallback.gaze_x);
        self.gaze_y = fix(self.gaze_y, fallback.gaze_y);
        self.blush = fix(self.blush, fallback.blush);
        self.leg_dx = fix4(self.leg_dx, fallback.leg_dx);
        self.leg_lift = fix4(self.leg_lift, fallback.leg_lift);
        self.tail_lift = fix(self.tail_lift, fallback.tail_lift);
        self.tail_wag = fix(self.tail_wag, fallback.tail_wag);
        self.paw_lift = fix2(self.paw_lift, fallback.paw_lift);
        self.cover_eyes = fix(self.cover_eyes, fallback.cover_eyes);
        self.cover_peek = fix(self.cover_peek, fallback.cover_peek);
        self.face_groom = fix(self.face_groom, fallback.face_groom);
        self.hind_antenna = fix(self.hind_antenna, fallback.hind_antenna);
        self.head_dip = fix(self.head_dip, fallback.head_dip);
        self.tongue_out = fix(self.tongue_out, fallback.tongue_out);
        self.mouth_open = fix(self.mouth_open, fallback.mouth_open);
        self.lick_phase = fix(self.lick_phase, fallback.lick_phase);
        self.paw_spread = fix(self.paw_spread, fallback.paw_spread);
        self.pupil_scale = fix(self.pupil_scale, fallback.pupil_scale);
        self.fur_puff = fix(self.fur_puff, fallback.fur_puff);
        self.spine_arch = fix(self.spine_arch, fallback.spine_arch);
        self.spine_stretch = fix(self.spine_stretch, fallback.spine_stretch);
        self.limb_stretch = fix(self.limb_stretch, fallback.limb_stretch);
        self.neck_stretch = fix(self.neck_stretch, fallback.neck_stretch);
        self.body_tilt = fix(self.body_tilt, fallback.body_tilt);
        self.dangle = fix(self.dangle, fallback.dangle);
        self.ground_alpha = fix(self.ground_alpha, fallback.ground_alpha);
        self.landing_dust = fix(self.landing_dust, fallback.landing_dust);
        self.panic_run = fix(self.panic_run, fallback.panic_run);
        self.dizzy = fix(self.dizzy, fallback.dizzy);
        self.dizzy_phase = fix(self.dizzy_phase, fallback.dizzy_phase);

        let clamp = |v: f32, lo: f32, hi: f32| v.clamp(lo, hi);
        let wrap_phase = |v: f32| {
            let tau = std::f32::consts::TAU;
            if v.abs() >= tau { v % tau } else { v }
        };
        self.body_dx = clamp(self.body_dx, -256.0, 256.0);
        self.body_dy = clamp(self.body_dy, -256.0, 256.0);
        self.body_squash = clamp(self.body_squash, 0.5, 1.5);
        self.head_dx = clamp(self.head_dx, -128.0, 128.0);
        self.head_dy = clamp(self.head_dy, -128.0, 128.0);
        self.head_tilt = clamp(self.head_tilt, -90.0, 90.0);
        self.ear_l = clamp(self.ear_l, -90.0, 90.0);
        self.ear_r = clamp(self.ear_r, -90.0, 90.0);
        self.eye_open = clamp(self.eye_open, 0.0, 1.0);
        self.eye_l = clamp(self.eye_l, 0.0, 1.0);
        self.eye_r = clamp(self.eye_r, 0.0, 1.0);
        self.brow_press = clamp(self.brow_press, -1.0, 1.0);
        self.brow_tilt = clamp(self.brow_tilt, -1.0, 1.0);
        self.lower_lid = clamp(self.lower_lid, 0.0, 1.0);
        self.gaze_x = clamp(self.gaze_x, -1.0, 1.0);
        self.gaze_y = clamp(self.gaze_y, -1.0, 1.0);
        self.blush = clamp(self.blush, 0.0, 1.0);
        self.leg_dx = self.leg_dx.map(|v| clamp(v, -128.0, 128.0));
        self.leg_lift = self.leg_lift.map(|v| clamp(v, -128.0, 128.0));
        self.tail_lift = clamp(self.tail_lift, -120.0, 120.0);
        self.tail_wag = clamp(self.tail_wag, -120.0, 120.0);
        self.paw_lift = self.paw_lift.map(|v| clamp(v, -128.0, 128.0));
        self.cover_eyes = clamp(self.cover_eyes, 0.0, 1.0);
        self.cover_peek = clamp(self.cover_peek, 0.0, 1.0);
        self.face_groom = clamp(self.face_groom, 0.0, 1.0);
        self.hind_antenna = clamp(self.hind_antenna, 0.0, 1.0);
        self.head_dip = clamp(self.head_dip, 0.0, 1.0);
        self.tongue_out = clamp(self.tongue_out, 0.0, 1.0);
        self.mouth_open = clamp(self.mouth_open, 0.0, 1.0);
        self.lick_phase = wrap_phase(self.lick_phase);
        self.paw_spread = clamp(self.paw_spread, 0.0, 1.0);
        self.pupil_scale = clamp(self.pupil_scale, 0.28, 1.4);
        self.fur_puff = clamp(self.fur_puff, 0.0, 1.0);
        self.spine_arch = clamp(self.spine_arch, -1.0, 1.0);
        self.spine_stretch = clamp(self.spine_stretch, -0.35, 1.0);
        self.limb_stretch = clamp(self.limb_stretch, 0.0, 1.0);
        self.neck_stretch = clamp(self.neck_stretch, 0.0, 1.0);
        self.body_tilt = clamp(self.body_tilt, -35.0, 35.0);
        self.dangle = clamp(self.dangle, 0.0, 1.0);
        self.ground_alpha = clamp(self.ground_alpha, 0.0, 1.0);
        self.landing_dust = clamp(self.landing_dust, 0.0, 1.0);
        self.panic_run = clamp(self.panic_run, 0.0, 1.0);
        self.dizzy = clamp(self.dizzy, 0.0, 1.0);
        self.dizzy_phase = wrap_phase(self.dizzy_phase);
        self
    }
}

/// 真实猫咪竖腿舔毛节律生成器：
/// 每一舔分为“低头凑近大腿 -> 伸舌向上顺毛拉起 -> 收舌回位微停”三段，
/// `with_pause` 开启时每舔 3 下停顿半拍（眼神仍锁定大腿），避免呆板定格或舌头一直耷拉。
/// 返回 `(head_dip, head_dx, head_dy, head_tilt, tongue_out, lick_phase, leg_push, eye_open)`。
pub(crate) fn groom_lick_cycle(
    sec: f32,
    stroke_secs: f32,
    phase_offset: f32,
    with_pause: bool,
) -> (f32, f32, f32, f32, f32, f32, f32, f32) {
    let smooth = |t: f32| {
        let x = t.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;

    let t_total = sec + phase_offset * stroke_secs;
    let u = if with_pause {
        let bout = stroke_secs * 3.65;
        let in_bout = t_total.rem_euclid(bout);
        if in_bout >= stroke_secs * 3.0 {
            let p = ((in_bout - stroke_secs * 3.0) / (stroke_secs * 0.65)).clamp(0.0, 1.0);
            let breathe = (p * std::f32::consts::PI).sin();
            return (
                0.78 - 0.02 * breathe,
                0.0,
                -1.5 - 0.8 * breathe,
                2.5 + 1.5 * breathe,
                0.0,
                0.0,
                0.0,
                0.66,
            );
        }
        (in_bout / stroke_secs).fract()
    } else {
        (t_total / stroke_secs).fract()
    };

    if u < 0.24 {
        let s = smooth(u / 0.24);
        let tongue = smooth((u - 0.08) / 0.16) * 0.95;
        (
            lerp(0.78, 0.98, s),
            lerp(0.0, -5.5, s),
            lerp(-1.5, 5.0, s),
            lerp(2.5, -9.0, s),
            tongue,
            lerp(-1.2, -0.6, s),
            s * 0.35,
            lerp(0.64, 0.14, s),
        )
    } else if u < 0.62 {
        let t = (u - 0.24) / 0.38;
        let s = smooth(t);
        let tongue = if t < 0.62 {
            0.95
        } else {
            lerp(0.95, 0.0, smooth((t - 0.62) / 0.38))
        };
        (
            lerp(0.98, 0.72, s),
            lerp(-5.5, 1.5, s),
            lerp(5.0, -4.5, s),
            lerp(-9.0, 6.0, s),
            tongue,
            lerp(-0.6, 1.4, s),
            0.35 + 0.65 * (t * std::f32::consts::PI).sin(),
            lerp(0.14, 0.48, s),
        )
    } else {
        let s = smooth((u - 0.62) / 0.38);
        (
            lerp(0.72, 0.78, s),
            lerp(1.5, 0.0, s),
            lerp(-4.5, -1.5, s),
            lerp(6.0, 2.5, s),
            0.0,
            0.0,
            (1.0 - s) * 0.2,
            lerp(0.48, 0.64, s),
        )
    }
}
