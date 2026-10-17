//! 行为状态机除发呆（`Idle`）外各行为的帧姿态合成。

use super::*;

impl BehaviorState {
    pub(super) fn apply_active_pose(&self, t: f32, pose: &mut Pose) {
        let phase = self.runner.active.phase;
        match self.current {
            Behavior::Idle => {}
            Behavior::Sleep => {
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
                pose.mode = BodyMode::Stand;
                let k = (t * 1000.0 / POUNCE_MS as f32).clamp(0.0, 1.0);
                if k < 0.38 {
                    // 1. 蓄力压低 + 经典扭屁股（butt wiggle）准备起跳
                    let u = k / 0.38;
                    let wiggle = (u * PI * 5.0).sin() * (0.4 + 0.6 * u);
                    pose.body_squash = 1.0 - 0.24 * u;
                    pose.body_dx = wiggle * 3.8;
                    pose.body_dy = 5.5 * u;
                    pose.spine_arch = -0.35 * u;
                    pose.body_tilt = 10.0 * u;
                    pose.head_dx = 3.0 * u;
                    pose.head_dy = 6.0 * u;
                    pose.head_tilt = -6.0 * u;
                    pose.ear_l = -16.0 * u;
                    pose.ear_r = -14.0 * u;
                    pose.leg_dx = [-4.0 * u, -4.0 * u, -6.0 * u, -6.0 * u];
                    pose.tail_lift = -8.0 * u;
                    pose.tail_wag = wiggle * 34.0;
                } else if k < 0.78 {
                    // 2. 抛物线腾空扑出：双前爪前伸抓扑、脊柱舒展拉长
                    let u = (k - 0.38) / 0.40;
                    let arc = (u * PI).sin();
                    pose.body_squash = 1.16 + 0.06 * arc;
                    pose.body_dy = -15.0 * arc;
                    pose.spine_arch = -0.25 * arc;
                    pose.body_tilt = -12.0 * (1.0 - 2.0 * u);
                    pose.head_dx = 5.0 * arc;
                    pose.head_dy = -3.0 * arc;
                    pose.head_tilt = -5.0;
                    pose.ear_l = -12.0;
                    pose.ear_r = -10.0;
                    pose.leg_dx = [11.5 * arc, 10.5 * arc, -9.0 * arc, -8.5 * arc];
                    pose.leg_lift = [10.0 * arc, 9.0 * arc, 5.0 * arc, 4.5 * arc];
                    pose.tail_lift = 14.0 * arc;
                    pose.tail_wag = 18.0;
                } else {
                    // 3. 落地缓冲压扁再回弹
                    let u = (k - 0.78) / 0.22;
                    let cushion = (u * PI).sin();
                    pose.body_squash = 1.0 - 0.20 * cushion;
                    pose.body_dy = 4.5 * cushion;
                    pose.spine_arch = 0.25 * cushion;
                    pose.body_tilt = 4.0 * cushion;
                    pose.head_dy = 4.0 * cushion;
                    pose.leg_dx = [
                        4.0 * (1.0 - u),
                        4.0 * (1.0 - u),
                        -2.0 * (1.0 - u),
                        -2.0 * (1.0 - u),
                    ];
                }
                pose.eye_open = 1.0;
                pose.pupil_scale = 1.35;
                pose.fur_puff = 0.55;
                pose.paw_spread = 0.9;
            }
            Behavior::Watch => {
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
            Behavior::Stretch => {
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
            Behavior::Greet => {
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
                pose.eye_open = 1.0;
                pose.ear_l = -14.0;
                pose.ear_r = -14.0;
                pose.paw_spread = 0.55;
                pose.pupil_scale = 1.22;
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
                    pose.body_squash = 1.0 - 0.22 * cushion;
                    pose.body_dy = 5.0 * cushion;
                    pose.spine_arch = 0.24 * cushion;
                    pose.head_dy = 4.5 * cushion;
                    pose.ear_l = -10.0 * cushion;
                    pose.ear_r = -10.0 * cushion;
                    pose.tail_lift = 10.0 * cushion;
                    pose.paw_spread = 0.5 * cushion;
                } else {
                    pose.dangle = 0.72;
                    pose.spine_arch = -0.15;
                    pose.body_squash = 1.12;
                    pose.body_dy = -3.0;
                    pose.head_dy = -2.0;
                    pose.eye_open = 1.0;
                    pose.ear_l = -18.0;
                    pose.ear_r = -18.0;
                    pose.tail_lift = 24.0;
                    pose.paw_spread = 0.8;
                    pose.pupil_scale = 1.28;
                    pose.emotion = Emotion::Curious;
                }
            }
            Behavior::Groom => {
                pose.mode = BodyMode::Sit;
                let total_s = self.groom_total_s();
                let style = match self.runner.active.payload {
                    ActionPayload::Groom { style } => style,
                    _ => GroomStyle::FacePaw,
                };
                apply_groom(t, total_s, style, pose);
            }
            Behavior::Yawn => {
                pose.mode = BodyMode::Sit;
                pose.emotion = Emotion::Sleepy;
                apply_yawn(t, pose);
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
                    apply_jump(j, pose);
                }
            }
            Behavior::Peek => self.apply_peek_pose(t, pose),
            Behavior::Knead => {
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
                pose.ear_r = -4.0 - (phase * 0.5).sin() * 2.0;
                pose.tail_wag = (t * 1.4).sin() * 9.0;
                pose.tail_lift = 3.0 + (t * 0.9).sin() * 2.5;
            }
        }
    }
}

pub(super) fn groom_fade_weight(t: f32, total_s: f32) -> f32 {
    let fade_in = (t / 0.45).clamp(0.0, 1.0);
    let fade_out = ((total_s - t) / 0.45).clamp(0.0, 1.0);
    fade_in.min(fade_out)
}

pub(super) fn groom_hind_antenna(t: f32, total_s: f32) -> f32 {
    let w = groom_fade_weight(t, total_s);
    let (_, _, _, _, _, _, leg_push, _) = crate::pose::groom_lick_cycle(t, 1.35, 0.15, false);
    ((0.94 + leg_push * 0.05) * w).clamp(0.0, 1.0)
}

fn apply_groom(t: f32, total_s: f32, style: GroomStyle, pose: &mut Pose) {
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
            pose.ear_r = -8.0 * w;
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
            pose.ear_r = -6.0 * w;
            pose.tail_wag = (t * 1.8).sin() * 9.0;
            pose.fur_puff = 0.22 * w;
        }
    }
}

fn apply_yawn(t: f32, pose: &mut Pose) {
    let k = (t * 1000.0 / YAWN_MS as f32).clamp(0.0, 1.0);
    if k < 0.30 {
        let s = smoothstep(k / 0.30);
        pose.body_squash = 1.0 + 0.08 * s;
        pose.spine_arch = 0.14 * s;
        pose.head_dy = -2.5 * s;
        pose.head_tilt = -14.0 * s;
        pose.ear_l = -12.0 * s;
        pose.ear_r = -10.0 * s;
        pose.eye_open = 1.0 - 0.85 * s;
        pose.tongue_out = 0.35 * s;
        pose.paw_spread = 0.25 * s;
    } else if k < 0.72 {
        let tremble = (t * 30.0).sin() * 0.6;
        pose.body_squash = 1.08;
        pose.spine_arch = 0.18;
        pose.head_dy = -3.0 + tremble * 0.4;
        pose.head_tilt = -15.0 + tremble;
        pose.ear_l = -14.0;
        pose.ear_r = -12.0;
        pose.eye_open = 0.08;
        pose.tongue_out = 0.60;
        pose.paw_spread = 0.35;
        pose.tail_lift = 8.0;
    } else {
        let back = 1.0 - smoothstep((k - 0.72) / 0.28);
        pose.body_squash = 1.0 + 0.08 * back;
        pose.spine_arch = 0.18 * back;
        pose.head_dy = -3.0 * back;
        pose.head_tilt = -15.0 * back;
        pose.ear_l = -14.0 * back;
        pose.ear_r = -12.0 * back;
        pose.eye_open = 1.0 - 0.92 * back;
        pose.tongue_out = 0.60 * back;
        pose.paw_spread = 0.35 * back;
        pose.tail_lift = 8.0 * back;
    }
    pose.fur_puff = 0.22;
}

/// 跳跃三阶段（蓄力、飞行、落地缓冲）姿态；所有旋转字段单位均为度（见 ADR-002）。
fn apply_jump(j: &JumpState, pose: &mut Pose) {
    match j.phase {
        JumpPhase::Anticipation => {
            let u = (j.phase_ms as f32 / j.phase_dur_ms.max(1) as f32).clamp(0.0, 1.0);
            let s = smoothstep(u);
            pose.dangle = 0.0;
            pose.body_squash = 1.0 - 0.18 * s;
            pose.body_dy = 6.0 * s;
            pose.spine_arch = 0.22 * s;
            pose.body_tilt = 5.0 * s;
            pose.head_dy = 4.5 * s;
            pose.head_tilt = -4.0 * s;
            pose.ear_l = -10.0 * s;
            pose.ear_r = -10.0 * s;
            pose.tail_lift = -6.0 * s;
            pose.paw_spread = 0.35 * s;
            pose.eye_open = 1.0;
            pose.pupil_scale = 1.16;
            pose.emotion = Emotion::Curious;
        }
        JumpPhase::Flight => {
            let pitch = if let Some(arc) = j.arc {
                let vy = arc.vy_at(j.phase_ms as f64 / 1000.0);
                // 以重标定重力作尺度归一化，保证不同 DPI 下俯仰与伸展一致。
                let ref_vy = if arc.g.is_finite() {
                    (arc.g * 0.45).max(1.0)
                } else {
                    1.0
                };
                let raw = (vy / ref_vy) as f32;
                if raw.is_finite() {
                    raw.clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let ascend = (-pitch).max(0.0);
            let descend = pitch.max(0.0);
            let apex = 1.0 - pitch.abs();
            pose.dangle = 0.35 * descend;
            pose.body_squash = 1.08 + 0.08 * ascend + 0.02 * descend;
            pose.body_dy = -2.5 * ascend + 1.5 * descend;
            pose.spine_arch = -0.14 * ascend + 0.14 * apex - 0.10 * descend;
            pose.body_tilt = -16.0 * ascend + 14.0 * descend;
            pose.head_dy = -2.0 * ascend - 1.0 * descend;
            pose.head_tilt = -6.0 * ascend + 5.0 * descend;
            pose.leg_dx = [
                7.0 * ascend + 5.0 * descend,
                5.5 * ascend + 4.0 * descend,
                -8.0 * ascend - 3.0 * descend,
                -6.5 * ascend - 2.0 * descend,
            ];
            pose.leg_lift = [
                8.0 * ascend + 2.0 * descend,
                7.0 * ascend + 1.5 * descend,
                4.0 * ascend + 6.0 * descend,
                3.5 * ascend + 5.0 * descend,
            ];
            pose.eye_open = 1.0;
            pose.ear_l = -14.0 - 4.0 * descend;
            pose.ear_r = -14.0 - 4.0 * descend;
            pose.tail_lift = 14.0 + 12.0 * descend;
            pose.paw_spread = 0.45 + 0.30 * descend;
            pose.pupil_scale = 1.24;
            pose.emotion = Emotion::Curious;
        }
        JumpPhase::Landing => {
            let u = (j.phase_ms as f32 / j.phase_dur_ms.max(1) as f32).clamp(0.0, 1.0);
            let cushion = (u * PI).sin();
            pose.dangle = 0.0;
            pose.body_squash = 1.0 - 0.19 * cushion;
            pose.body_dy = 4.5 * cushion;
            pose.spine_arch = 0.20 * cushion;
            pose.body_tilt = 3.0 * cushion;
            pose.head_dy = 4.0 * cushion;
            pose.ear_l = -9.0 * cushion;
            pose.ear_r = -9.0 * cushion;
            pose.tail_lift = 12.0 * cushion;
            pose.paw_spread = 0.45 * cushion;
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
