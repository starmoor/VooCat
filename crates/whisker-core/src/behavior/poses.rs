//! 行为状态机除发呆（`Idle`）外各行为的帧姿态合成与预览采样入口。
//! 子模块导航：扑跃、伸懒腰、舔毛、打哈欠、踩奶与下跳视差测距 `actions`。

use super::*;

mod actions;

pub(super) use actions::{groom_fade_weight, groom_hind_antenna};

impl BehaviorState {
    /// 基于动作启动单调时刻的确定性 splitmix 哈希决定走主姿态还是第二姿态变体。
    /// `started == None` 或 `MonoMs(0)`（含 `sample_preview_pose` 与既有快照）严格返回 `false`。
    pub(super) fn use_second_variant(&self) -> bool {
        let Some(started) = self.runner.active.started else {
            return false;
        };
        if started.0 == 0 {
            return false;
        }
        let mut x = started.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 31;
        (x & 1) == 1
    }

    pub(super) fn apply_active_pose(&self, t: f32, pose: &mut Pose) {
        let phase = self.runner.active.phase;
        let second = self.use_second_variant();
        match self.current {
            Behavior::Idle => {}
            Behavior::Sleep => {
                if second {
                    actions::apply_variant(crate::pose::PoseVariant::SleepLoaf, t, pose);
                    pose.prop = Prop::Nest;
                    pose.eye_open = 0.0;
                    return;
                }
                pose.mode = BodyMode::Lie;
                pose.emotion = Emotion::Sleepy;
                pose.eye_open = 0.0;
                pose.gaze_x = 0.0;
                pose.gaze_y = 0.0;
                // 深睡时缓慢深沉的腹式呼吸与偶发尾尖轻抽。
                let breath = (t * TAU / 4.4).sin();
                pose.body_dy = breath * 1.1;
                pose.body_squash = 0.98 + 0.04 * breath;
                pose.spine_arch = 0.10 + 0.06 * breath;
                pose.head_dy = breath * 0.7;
                pose.head_tilt = 2.0 + breath * 1.2;
                let twitch = ((t * 0.55).sin() - 0.88).max(0.0) * 8.0;
                pose.tail_wag = (t * 9.0).sin() * 10.0 * twitch;
                pose.fur_puff = 0.38;
                pose.pupil_scale = 0.8;
                pose.prop = Prop::Nest;
            }
            Behavior::Walk => {
                pose.mode = BodyMode::Stand;
                // 四拍自然猫步：带弧线抬爪、轻微胸口起伏、头部保持稳定、尾巴轻摇平衡。
                walk_cycle(pose, phase, 6.2, 5.2);
                pose.spine_arch = (phase * 2.0).sin() * 0.08;
                pose.body_tilt = (phase * 2.0).cos() * 1.8;
                pose.head_dy = -pose.body_dy * 0.45;
                pose.head_tilt = phase.sin() * 2.2;
                pose.tail_lift = 10.0 + phase.sin() * 4.0;
                pose.tail_wag = (phase * 0.5).sin() * 22.0;
            }
            Behavior::ChaseCursor | Behavior::ChasePeer => {
                pose.mode = BodyMode::Stand;
                // 疾跑扑逐：脊柱屈伸波浪（腾空拉长 -> 落地收腰）、身体前倾冲刺、飞机耳、大瞳孔。
                let wave = phase.sin();
                let stride_f = phase.sin();
                let stride_b = (phase + 0.85).sin();
                pose.leg_dx = [
                    stride_f * 10.5,
                    (phase + 0.35).sin() * 9.5,
                    -stride_b * 10.0,
                    -(phase + 1.2).sin() * 9.0,
                ];
                pose.leg_lift = [
                    stride_f.max(0.0) * 7.5,
                    (phase + 0.35).sin().max(0.0) * 7.0,
                    (-stride_b).max(0.0) * 6.5,
                    (-(phase + 1.2).sin()).max(0.0) * 6.0,
                ];
                pose.spine_arch = -0.22 * wave;
                pose.body_tilt = 7.5 + 3.5 * wave;
                pose.body_squash = 1.08 + 0.08 * wave;
                pose.body_dy = -3.0 - wave.max(0.0) * 4.5;
                pose.head_dx = 4.5;
                pose.head_dy = 2.0;
                pose.head_tilt = -4.0;
                pose.ear_l = -14.0;
                pose.ear_r = -10.0;
                pose.tail_lift = -4.0;
                pose.tail_wag = (phase * 0.5).sin() * 28.0;
                pose.eye_open = 1.0;
                pose.pupil_scale = 1.32;
                pose.fur_puff = 0.28;
                pose.paw_spread = 0.55;
            }
            Behavior::Pounce => {
                let pounce = match &self.runner.active.payload {
                    ActionPayload::Pounce(p) => Some(p),
                    _ => None,
                };
                actions::apply_pounce(t, pounce, pose);
            }
            Behavior::Watch => {
                if second {
                    actions::apply_variant(crate::pose::PoseVariant::WatchCrouch, t, pose);
                    return;
                }
                pose.mode = BodyMode::Sit;
                pose.emotion = Emotion::Curious;
                // 警觉坐姿微前倾，双耳锁定声源，尾尖高频小幅轻甩。
                pose.spine_arch = -0.10;
                pose.body_tilt = 3.5;
                pose.head_dx = 2.5;
                pose.head_dy = 1.5;
                pose.ear_l = -10.0;
                pose.ear_r = 10.0 + if (t * 1.9).sin() > 0.90 { 9.0 } else { 0.0 };
                pose.tail_lift = -4.0;
                pose.tail_wag = (t * 8.5).sin() * 14.0;
                pose.eye_open = 1.0;
                pose.pupil_scale = 1.22;
                pose.paw_spread = 0.2;
            }
            Behavior::Type => {
                if second {
                    actions::apply_variant(crate::pose::PoseVariant::TypeSleepy, t, pose);
                    return;
                }
                pose.mode = BodyMode::Sit;
                pose.prop = Prop::Keyboard;
                // 认真敲键盘：微微前倾，双爪有节奏交替拍打倾斜键盘，头部随节奏轻点，偶尔抬眼瞟一眼屏幕。
                let glance = ((t * 0.75).sin() > 0.86) as i32 as f32;
                pose.gaze_x = geom::local_to_pose_gaze_x(0.15 * glance, pose.flip, 0.0);
                pose.gaze_y = 0.56 * (1.0 - glance) - 0.15 * glance;
                pose.spine_arch = 0.14;
                pose.body_tilt = 5.0;
                pose.head_dy = 1.8 + (phase * 0.5).sin().abs() * 1.6;
                pose.head_tilt = (phase * 0.5).sin() * 3.5;
                let near_lift = phase.sin().max(0.0) * 5.8;
                let far_lift = (phase + PI).sin().max(0.0) * 5.8;
                pose.paw_lift = [near_lift, far_lift];
                pose.paw_spread = 0.18 + 0.18 * (1.0 - near_lift.min(far_lift) / 5.8);
                pose.ear_l = -4.0 + phase.sin() * 2.5;
                pose.ear_r = 4.0 - phase.sin() * 2.5;
                pose.tail_wag = (t * 3.2).sin() * 10.0;
            }
            Behavior::Stretch => actions::apply_stretch(t, second, pose),
            Behavior::Greet => {
                if second {
                    actions::apply_variant(crate::pose::PoseVariant::GreetBlink, t, pose);
                    return;
                }
                pose.mode = BodyMode::Stand;
                pose.emotion = Emotion::Curious;
                // 友好问候：直立微昂头、好奇歪头、高举问号尾、双耳前倾。
                pose.spine_arch = 0.08;
                pose.body_tilt = -3.0;
                pose.ear_l = -12.0;
                pose.ear_r = 12.0;
                pose.head_tilt = (t * 2.8).sin() * 8.5;
                pose.head_dy = -1.5;
                pose.tail_lift = 20.0;
                pose.tail_wag = (t * 4.5).sin() * 14.0;
                pose.eye_open = 1.0;
                pose.pupil_scale = 1.18;
                pose.fur_puff = 0.22;
            }
            Behavior::Nuzzle => {
                if second {
                    actions::apply_variant(crate::pose::PoseVariant::PetNuzzle, t, pose);
                    pose.blush = 1.0;
                    return;
                }
                pose.mode = BodyMode::Stand;
                pose.emotion = Emotion::Happy;
                // 亲昵贴贴：脸颊做 8 字形轻蹭、眯眼脸红、身体暖暖贴过去、高尾巴欢快摇摆。
                let w = t * 6.5;
                pose.blush = 1.0;
                pose.spine_arch = 0.18 + 0.08 * w.sin();
                pose.body_tilt = -4.0 + w.cos() * 3.0;
                pose.body_dx = w.sin() * 3.2;
                pose.body_squash = 0.94 + 0.06 * w.cos();
                pose.head_dx = w.sin() * 5.2;
                pose.head_dy = (w * 2.0).sin() * 2.4;
                pose.head_tilt = w.sin() * 12.5;
                pose.ear_l = -6.0;
                pose.ear_r = 6.0;
                pose.eye_open = 0.22;
                pose.tail_lift = 22.0;
                pose.tail_wag = (t * 8.0).sin() * 26.0;
                pose.pupil_scale = 1.25;
                pose.fur_puff = 0.32;
            }
            Behavior::Held => {
                if second {
                    actions::apply_held_long(t, self.drag_shake_intensity(), pose);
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
                let shake = self.drag_shake_intensity();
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
            Behavior::Drop => {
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
                } = self.runner.active.payload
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
            Behavior::Groom => {
                pose.mode = BodyMode::Sit;
                let total_s = self.groom_total_s();
                let style = match self.runner.active.payload {
                    ActionPayload::Groom { style } => style,
                    _ => GroomStyle::FacePaw,
                };
                actions::apply_groom(t, total_s, style, pose);
            }
            Behavior::Yawn => {
                pose.mode = BodyMode::Sit;
                pose.emotion = Emotion::Sleepy;
                actions::apply_yawn(t, second, pose);
            }
            Behavior::Jump => {
                pose.mode = BodyMode::Stand;
                pose.prop = Prop::None;
                pose.head_dip = 0.0;
                pose.hind_antenna = 0.0;
                pose.tongue_out = 0.0;
                pose.cover_eyes = 0.0;
                pose.cover_peek = 0.0;
                if let ActionPayload::Jump(ref j) = self.runner.active.payload {
                    jump_pose::apply_jump(j, pose);
                    actions::apply_jump_down_parallax(j, pose);
                }
            }
            Behavior::Peek => self.apply_peek_pose(t, pose),
            Behavior::Knead => actions::apply_knead(t, phase, second, pose),
        }
    }
}

/// 无状态预览采样：直接复用内核主动作与微动作姿态公式，供 `voocat render` 出图与条带采样，避免手工复制公式漂移。
pub fn sample_preview_pose(
    behavior: Behavior,
    payload: ActionPayload,
    t_sec: f32,
    phase: f32,
    duration_ms: u64,
    micro: Option<(MicroId, u64)>,
) -> Pose {
    let mut state = BehaviorState::new(Point::new(0, 0), 1);
    state.current = behavior;
    state.runner.active = ActiveAction {
        behavior,
        started: Some(MonoMs(0)),
        deadline: (duration_ms > 0).then_some(MonoMs(duration_ms)),
        phase: if phase.is_finite() { phase } else { 0.0 },
        on_fail: StepFail::Abort,
        payload,
    };
    let t = if t_sec.is_finite() {
        t_sec.max(0.0)
    } else {
        0.0
    };
    let mut pose = Pose::default();
    state.apply_active_pose(t, &mut pose);
    if let Some((id, elapsed_ms)) = micro {
        micro_poses::apply_micro(
            ActiveMicro {
                id,
                elapsed_ms,
                variant: 0,
            },
            &mut pose,
        );
    }
    pose
}

#[cfg(test)]
#[path = "variant_tests.rs"]
mod variant_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        pose::{PoseVariant, sample_pose_variant},
        terrain::{JumpKind, SurfaceId},
    };

    fn make_jump_pose(kind: JumpKind, phase: JumpPhase, phase_ms: u64) -> Pose {
        let plan = JumpPlan {
            kind,
            target: SurfaceId::WorkFloor(0),
            target_seg: 0,
            takeoff_x: 300,
            land_foot: Point::new(420, 900),
        };
        let jump = JumpState {
            plan,
            phase,
            phase_ms,
            phase_dur_ms: 400,
            arc: None,
            takeoff_surface: SurfaceId::WindowTop { id: 1, pid: 1 },
        };
        sample_preview_pose(Behavior::Jump, ActionPayload::Jump(jump), 0.0, 0.0, 0, None)
    }

    #[test]
    fn jump_down_anticipation_adds_restrained_head_parallax_bob() {
        let up_q1 = make_jump_pose(JumpKind::JumpUp, JumpPhase::Anticipation, 50);
        let down_q1 = make_jump_pose(JumpKind::JumpDown, JumpPhase::Anticipation, 50);
        let down_q3 = make_jump_pose(JumpKind::JumpDown, JumpPhase::Anticipation, 150);
        let down_end = make_jump_pose(JumpKind::JumpDown, JumpPhase::Anticipation, 390);

        // 下跳蓄力波峰与波谷存在克制的上下视差微摆，且盯向下落点。
        assert!(down_q1.head_dy > down_q3.head_dy + 1.5);
        assert!((down_q1.head_dy - down_q3.head_dy) < 6.0);
        assert!(down_q1.gaze_y > 0.65 && down_q3.gaze_y > 0.55);
        assert!(down_q1.head_tilt > up_q1.head_tilt);
        // 起跳临近收尾（u >= 0.96）时微摆收敛锁定，仅保留稳定低头盯落点。
        assert!(down_end.gaze_y >= 0.70);

        // 上跳与飞行阶段不受影响。
        let up_flight = make_jump_pose(JumpKind::JumpUp, JumpPhase::Flight, 120);
        let down_flight = make_jump_pose(JumpKind::JumpDown, JumpPhase::Flight, 120);
        assert_eq!(up_flight.head_dy, down_flight.head_dy);
        assert_eq!(up_flight.head_tilt, down_flight.head_tilt);
    }

    #[test]
    fn second_pose_variants_distinct_from_base_and_handle_non_finite_time() {
        let stretch_base = sample_preview_pose(
            Behavior::Stretch,
            ActionPayload::None,
            0.65,
            0.0,
            1300,
            None,
        );
        let stretch_bow = sample_pose_variant(PoseVariant::StretchBow, 0.80);
        assert!(stretch_bow.body_tilt > stretch_base.body_tilt + 6.0);
        assert!(stretch_bow.leg_dx[0] > stretch_base.leg_dx[0] + 10.0);
        assert_eq!(stretch_bow.leg_lift, [0.0; 4]);

        let sleep_base =
            sample_preview_pose(Behavior::Sleep, ActionPayload::None, 0.80, 0.0, 0, None);
        let sleep_loaf = sample_pose_variant(PoseVariant::SleepLoaf, 0.80);
        assert_eq!(sleep_loaf.mode, BodyMode::Lie);
        assert_eq!(sleep_loaf.prop, Prop::None);
        assert_ne!(sleep_loaf.prop, sleep_base.prop);
        assert!(sleep_loaf.leg_dx[0] < -10.0);
        assert!(sleep_loaf.fur_puff <= 0.50);

        let yawn_base =
            sample_preview_pose(Behavior::Yawn, ActionPayload::None, 0.70, 0.0, 1400, None);
        let yawn_big = sample_pose_variant(PoseVariant::YawnBig, 0.80);
        assert!(yawn_big.head_tilt < yawn_base.head_tilt - 5.0);
        assert!(yawn_big.mouth_open >= 0.94);
        assert!(yawn_big.tongue_out >= 0.85);
        assert_eq!(yawn_base.tongue_out, 0.0);

        let nuzzle_base =
            sample_preview_pose(Behavior::Nuzzle, ActionPayload::None, 0.65, 0.0, 0, None);
        let pet_nuzzle = sample_pose_variant(PoseVariant::PetNuzzle, 0.65);
        assert_eq!(pet_nuzzle.mode, BodyMode::Sit);
        assert_ne!(pet_nuzzle.mode, nuzzle_base.mode);
        assert!(pet_nuzzle.eye_open < 0.12 && pet_nuzzle.blush > 0.8);

        let knead_base =
            sample_preview_pose(Behavior::Knead, ActionPayload::None, 0.60, 2.0, 0, None);
        let knead_bliss = sample_pose_variant(PoseVariant::KneadBliss, 0.60);
        assert_eq!(knead_bliss.prop, Prop::Blanket);
        assert!(knead_bliss.eye_open < 0.12 && knead_bliss.eye_open < knead_base.eye_open);
        assert!(knead_bliss.paw_lift[0] > 6.0);

        let watch_base =
            sample_preview_pose(Behavior::Watch, ActionPayload::None, 0.55, 0.0, 0, None);
        let watch_crouch = sample_pose_variant(PoseVariant::WatchCrouch, 0.55);
        assert_eq!(watch_crouch.mode, BodyMode::Stand);
        assert_ne!(watch_crouch.mode, watch_base.mode);
        assert!(watch_crouch.pupil_scale > watch_base.pupil_scale);
        assert!(watch_crouch.body_squash < 0.85 && watch_crouch.leg_dx[0] < 0.0);

        let greet_base =
            sample_preview_pose(Behavior::Greet, ActionPayload::None, 1.40, 0.0, 0, None);
        let greet_blink = sample_pose_variant(PoseVariant::GreetBlink, 1.40);
        let greet_open = sample_pose_variant(PoseVariant::GreetBlink, 0.0);
        assert_eq!(greet_blink.mode, BodyMode::Stand);
        assert_eq!(greet_blink.emotion, Emotion::Happy);
        assert!(greet_blink.eye_open < 0.12 && greet_open.eye_open > 0.95);
        assert!(greet_blink.tail_lift > greet_base.tail_lift);

        let type_base =
            sample_preview_pose(Behavior::Type, ActionPayload::None, 0.45, 6.3, 0, None);
        let type_sleepy = sample_pose_variant(PoseVariant::TypeSleepy, 1.60);
        assert_eq!(type_sleepy.prop, Prop::Keyboard);
        assert_eq!(type_sleepy.emotion, Emotion::Sleepy);
        assert!(type_sleepy.eye_open > 0.12 && type_sleepy.eye_open < 0.35);
        assert!(type_sleepy.head_tilt > type_base.head_tilt);

        let held_base = sample_preview_pose(
            Behavior::Held,
            ActionPayload::Held { struggled: false },
            0.0,
            0.0,
            5000,
            None,
        );
        let held_long = sample_pose_variant(PoseVariant::HeldLong, 0.70);
        assert!(held_long.dangle >= 0.80 && held_long.body_squash > held_base.body_squash + 0.30);
        assert!(held_long.body_squash <= 1.5 && held_long.eye_open < held_base.eye_open);

        for v in PoseVariant::ALL {
            assert_eq!(
                sample_pose_variant(v, f32::NAN),
                sample_pose_variant(v, 0.0)
            );
            assert_eq!(sample_pose_variant(v, -2.5), sample_pose_variant(v, 0.0));
            for step in 0..=8 {
                let t = v.default_span_secs() * (step as f32) / 8.0;
                let p = sample_pose_variant(v, t);
                assert_eq!(p, p.sanitized(), "{v:?} t={t} 应满足合法数值范围");
                assert!(p.body_dx.is_finite() && p.head_tilt.is_finite());
            }
        }
    }

    #[test]
    fn drop_airborne_extends_limbs_and_wags_tail_for_balance_without_dangle() {
        let held = sample_preview_pose(
            Behavior::Held,
            ActionPayload::Held { struggled: false },
            0.2,
            0.0,
            0,
            None,
        );
        assert_eq!(held.dangle, 1.0);

        let drop_a = sample_preview_pose(
            Behavior::Drop,
            ActionPayload::Drop {
                vx: 0.0,
                vy: 180.0,
                start_y: 400,
                from_struggle: false,
                landing_ms: None,
                impact: 0.7,
            },
            0.05,
            0.0,
            0,
            None,
        );
        let drop_b = sample_preview_pose(
            Behavior::Drop,
            ActionPayload::Drop {
                vx: 0.0,
                vy: 260.0,
                start_y: 400,
                from_struggle: false,
                landing_ms: None,
                impact: 0.7,
            },
            0.20,
            0.0,
            0,
            None,
        );
        for p in [drop_a, drop_b] {
            assert_eq!(p.dangle, 0.0);
            assert!(p.leg_dx[0] > 10.0 && p.leg_dx[2] < -10.0);
            assert!(p.paw_spread >= 0.85);
            assert!(p.tail_lift >= 30.0);
            assert_eq!(p.ground_alpha, 0.0);
            assert_eq!(p, p.sanitized());
        }
        assert!((drop_a.tail_wag - drop_b.tail_wag).abs() > 20.0);

        let land = sample_preview_pose(
            Behavior::Drop,
            ActionPayload::Drop {
                vx: 0.0,
                vy: 0.0,
                start_y: 400,
                from_struggle: false,
                landing_ms: Some(DROP_LANDING_MS / 2),
                impact: 0.85,
            },
            0.2,
            0.0,
            0,
            None,
        );
        assert_eq!(land.dangle, 0.0);
        assert!(land.body_squash < 0.85 && land.spine_stretch < -0.05);
    }
}
