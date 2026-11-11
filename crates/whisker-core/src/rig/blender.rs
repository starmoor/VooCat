//! 2D 骨骼惯性融合混合器 `RigBlender` 与弹簧阻尼积分器。
//! 子模块导航：速度状态与弹簧阻尼积分器 `springs`。

use super::*;

mod springs;

use springs::{RigVel, SpringGains, integrate_body_and_limbs, integrate_face_and_yaw};

/// 连续 Active Ragdoll 骨骼物理混合器：
/// - 任何动作切换、打断都保留当前位置与速度，绝不突兀回弹；
/// - 响应窗口移动/拖拽产生的加速度与落地/摸头冲量；
/// - 悬空拖拽时四肢和尾巴降低刚度并带轻欠阻尼，呈现自然布娃娃摆荡。
#[derive(Debug, Clone)]
pub struct RigBlender {
    current: Option<RigPose>,
    vel: RigVel,
    expr_settling: bool,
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
            expr_settling: false,
        }
    }

    /// 重置内部状态（例如开箱传送出场时）。
    pub fn reset(&mut self) {
        self.current = None;
        self.vel = RigVel::default();
        self.expr_settling = false;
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
            || v.spine_stretch.abs() > 0.05
            || v.limb_stretch.abs() > 0.05
            || v.neck_stretch.abs() > 0.05
            || self.expr_settling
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
            self.expr_settling = false;
            return target;
        }
        let Some(mut cur) = self.current else {
            self.current = Some(target);
            self.vel = RigVel::default();
            self.expr_settling = false;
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
            let inertia = if dangling { 0.56 } else { 0.14 };
            self.vel.pelvis[0] += ax * inertia * 0.55 * dt;
            self.vel.pelvis[1] += ay * inertia * 0.45 * dt;
            self.vel.head[0] += ax * inertia * 0.25 * dt;
            self.vel.head_tilt += (-ax * 0.022 * inertia).clamp(-160.0, 160.0) * dt;
            for i in 0..4 {
                // 悬空布娃娃：后腿（legs[2..4]）更长更沉，惯性增益约为前爪（legs[0..2]）的 1.35×。
                let limb_gain = if dangling {
                    if i < 2 { 0.85 } else { 1.15 }
                } else {
                    0.12
                };
                self.vel.legs[i].paw[0] += ax * limb_gain * dt;
                self.vel.legs[i].paw[1] += ay * limb_gain * 0.48 * dt;
                self.vel.legs[i].knee[0] += ax * limb_gain * 0.58 * dt;
                self.vel.legs[i].knee[1] += ay * limb_gain * 0.28 * dt;
            }
            for i in 1..4 {
                // 尾巴 3 节按节次递增（1 → 2 → 3）放大惯性，形成鞭梢 S 形滞后。
                let tail_gain = (i as f32) * if dangling { 0.42 } else { 0.14 };
                self.vel.tail[i][0] += ax * tail_gain * dt;
                self.vel.tail[i][1] += ay * tail_gain * 0.48 * dt;
            }
        }

        // 可变刚度与阻尼：悬空拖拽时按「躯干 → 前爪 → 后腿 → 尾节 1/2/3」逐级递减；正常地面态保持干脆利落。
        let gains = if dangling {
            SpringGains {
                w_body: 9.5,
                zeta_pelvis: 0.68,
                w_head: 14.0,
                w_limb: 6.2,
                zeta_limb: 0.50,
                front_knee: (7.2, 0.60),
                front_paw: (5.6, 0.50),
                hind_knee: (5.8, 0.54),
                hind_paw: (4.4, 0.44),
                tail_chain: [(6.5, 0.52), (4.8, 0.45), (3.5, 0.38)],
                dangling: true,
            }
        } else {
            let w_body = if sleeping { 10.0 } else { 15.0 };
            let w_limb = 17.5;
            let w_tail = if sleeping { 8.5 } else { 12.0 };
            SpringGains {
                w_body,
                zeta_pelvis: 1.0,
                w_head: 19.0,
                w_limb,
                zeta_limb: 1.0,
                front_knee: (w_limb, 1.0),
                front_paw: (w_limb, 1.0),
                hind_knee: (w_limb, 1.0),
                hind_paw: (w_limb, 1.0),
                tail_chain: [(w_tail, 0.82), (w_tail, 0.82), (w_tail, 0.82)],
                dangling: false,
            }
        };

        integrate_body_and_limbs(&mut cur, &mut self.vel, &target, gains, dt);
        integrate_face_and_yaw(&mut cur, &mut self.vel, &target, gains, dt);

        // 连续眉眼通道按帧率无关指数阻尼平滑过渡，避免动作切换时眉眼瞬间跳变；默认 0.0 零漂移。
        let expr_alpha = 1.0 - (-18.0 * dt).exp();
        let mut expr_moving = false;
        let mut blend_expr = |c: f32, t: f32, lo: f32, hi: f32| -> f32 {
            let t = if t.is_finite() { t.clamp(lo, hi) } else { 0.0 };
            let c = if c.is_finite() { c.clamp(lo, hi) } else { 0.0 };
            let diff = t - c;
            if diff.abs() < 1e-4 {
                t
            } else {
                let next = (c + diff * expr_alpha).clamp(lo, hi);
                if (t - next).abs() > 2e-3 {
                    expr_moving = true;
                }
                next
            }
        };
        cur.brow_press = blend_expr(cur.brow_press, target.brow_press, -1.0, 1.0);
        cur.brow_tilt = blend_expr(cur.brow_tilt, target.brow_tilt, -1.0, 1.0);
        cur.lower_lid = blend_expr(cur.lower_lid, target.lower_lid, 0.0, 1.0);
        self.expr_settling = expr_moving;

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

    #[test]
    fn stretch_fields_blend_smoothly_and_conserve_torso_volume() {
        let base = RigPose::from_pose(&Pose::default());
        let dart_pose = Pose {
            spine_stretch: 0.9,
            limb_stretch: 0.9,
            neck_stretch: 0.8,
            ..Pose::default()
        };
        let stretched = RigPose::from_pose(&dart_pose);
        let base_span = (base.chest[0] - base.pelvis[0]).hypot(base.chest[1] - base.pelvis[1]);
        let stretched_span = (stretched.chest[0] - stretched.pelvis[0])
            .hypot(stretched.chest[1] - stretched.pelvis[1]);
        assert!(
            stretched_span > base_span * 1.25,
            "脊柱应明显拉长：{stretched_span} vs {base_span}"
        );
        assert!(
            stretched.torso_belly_drop < base.torso_belly_drop,
            "体积守恒应使肚腩收细：{} vs {}",
            stretched.torso_belly_drop,
            base.torso_belly_drop
        );
        assert!(stretched.dart_intensity() > 0.7);

        let mut b = RigBlender::new();
        let _ = b.step(base, 16.0);
        let mid = b.step(stretched, 16.0);
        assert!(mid.spine_stretch > 0.0 && mid.spine_stretch < stretched.spine_stretch);
        assert!(b.is_settling(), "拉伸过渡中应保持 is_settling");
    }

    #[test]
    fn dangling_chain_lag_hind_exceeds_front_and_tail_tip_trails_root() {
        let held = RigPose::from_pose(&Pose {
            dangle: 1.0,
            ..Pose::default()
        });
        let mut b = RigBlender::new();
        let _ = b.step(held, 16.0);

        let mut max_front_lag = 0.0f32;
        let mut max_hind_lag = 0.0f32;
        let mut peak_t1_frame = 0usize;
        let mut peak_t3_frame = 0usize;
        let mut peak_t1_dx = 0.0f32;
        let mut peak_t3_dx = 0.0f32;

        // 注入 10 帧横向加速脉冲后急停，观察次级滞后与回荡。
        for frame in 0..40 {
            let accel = if frame < 10 {
                [1400.0, 0.0]
            } else {
                [0.0, 0.0]
            };
            let out = b.step_with_forces(held, 16.0, accel);
            for i in 0..4 {
                assert!(out.legs[i].paw[0].is_finite() && out.legs[i].paw[1].is_finite());
                assert!(out.legs[i].knee[0].is_finite() && out.legs[i].knee[1].is_finite());
                let d = (out.legs[i].paw[0] - held.legs[i].paw[0])
                    .hypot(out.legs[i].paw[1] - held.legs[i].paw[1]);
                assert!(d <= 52.5, "腿部关节不应超过防脱节钳制上限：{d}");
            }
            let front_lag = (out.legs[0].paw[0] - held.legs[0].paw[0]).abs();
            let hind_lag = (out.legs[2].paw[0] - held.legs[2].paw[0]).abs();
            max_front_lag = max_front_lag.max(front_lag);
            max_hind_lag = max_hind_lag.max(hind_lag);

            let t1_dx = (out.tail[1][0] - held.tail[1][0]).abs();
            let t3_dx = (out.tail[3][0] - held.tail[3][0]).abs();
            if t1_dx > peak_t1_dx {
                peak_t1_dx = t1_dx;
                peak_t1_frame = frame;
            }
            if t3_dx > peak_t3_dx {
                peak_t3_dx = t3_dx;
                peak_t3_frame = frame;
            }
            assert!(out.tail[3][0].is_finite() && out.tail[3][1].is_finite());
        }

        assert!(
            max_hind_lag > max_front_lag * 1.15,
            "后腿滞后摆幅({max_hind_lag})应明显大于前爪({max_front_lag})"
        );
        assert!(
            peak_t3_dx > peak_t1_dx * 1.5,
            "尾尖摆幅({peak_t3_dx})应显著大于尾根第一节({peak_t1_dx})"
        );
        assert!(
            peak_t3_frame > peak_t1_frame,
            "尾尖峰值帧({peak_t3_frame})应晚于尾根第一节({peak_t1_frame})"
        );
    }
}
