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
                    (pose.tail_lift, pose.tail_wag) =
                        (-3.0 * pre + 14.0 * a, 16.0 * (1.0 - 2.0 * u));
                    pose.gaze_x = geom::local_to_pose_gaze_x(0.72, pose.flip, 0.0);
                    pose.gaze_y = 0.35 + 0.25 * u;
                    (0.50, 0.95)
                } else {
                    // 3. 落地压扁缓冲再回弹
                    let u = (k - 0.76) / 0.24;
                    let (c, r) = ((u * PI).sin().max(0.0), 1.0 - smoothstep(u));
                    (pose.body_squash, pose.body_dx, pose.body_dy) =
                        (1.0 - 0.22 * c, 1.5 * r, 6.5 * c);
                    (pose.spine_arch, pose.body_tilt) = (0.30 * c, 7.5 * c);
                    (pose.head_dx, pose.head_dy, pose.head_tilt) = (1.5 * c, 6.5 * c, 4.0 * c);
                    (pose.ear_l, pose.ear_r, pose.tail_lift) = (-10.0 * c, -8.0 * c, 10.0 * c);
                    pose.leg_dx = [5.0 * r, 4.0 * r, -3.5 * r, -3.0 * r];
                    (0.58 * r, 0.75 * r)
                };
                (pose.eye_open, pose.pupil_scale) = (1.0, 1.35);
                (pose.fur_puff, pose.paw_spread) = (puff, spread);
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
                    pose.body_squash = 1.0 - 0.22 * cushion;
                    pose.body_dy = 5.0 * cushion;
                    pose.spine_arch = 0.24 * cushion;
                    pose.head_dy = 4.5 * cushion;
                    pose.ear_l = -10.0 * cushion;
                    pose.ear_r = 10.0 * cushion;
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
                    pose.ear_r = 18.0;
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
                    jump_pose::apply_jump(j, pose);
                    apply_jump_down_parallax(j, pose);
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
                pose.ear_r = 4.0 - (phase * 0.5).sin() * 2.0;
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

fn apply_yawn(t: f32, pose: &mut Pose) {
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

/// `ID-39` 真猫写生：高处下跳蓄力前克制的「头部上下微摆视差测距」与盯落点细节。
/// 仅作用于 `JumpKind::JumpDown` 的 `Anticipation` 阶段，起跳收尾段平滑收敛避免抖动，且不影响上跳/平跳。
fn apply_jump_down_parallax(j: &JumpState, pose: &mut Pose) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{JumpKind, SurfaceId};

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
}
