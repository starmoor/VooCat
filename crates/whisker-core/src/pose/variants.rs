//! `ID-40` / `ID-39` 高频动作的第二姿态变体采样（纯姿态层，供预览与后续随机变体池复用）。

use std::f32::consts::{PI, TAU};

use super::{BodyMode, Emotion, Pose, Prop};

/// `ID-40` / `ID-39` 前趴拜佛式伸懒腰变体总时长（毫秒）。
pub const STRETCH_BOW_MS: u64 = 1600;
/// `ID-40` / `ID-39` 后仰卷舌大哈欠变体总时长（毫秒）。
pub const YAWN_BIG_MS: u64 = 1600;

/// 高频动作的第二姿态变体（纯姿态层，供 `voocat render` 预览与后续状态机随机变体池复用）。
/// 通过已公开的 `pose` 模块重导出以避开 `behavior.rs` 并发文件锁，待解锁后可由 `behavior` 统一接入。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoseVariant {
    /// 前趴拜佛式伸懒腰：前爪远伸贴地、肩低臀高、尾微翘微卷。
    StretchBow,
    /// 揣手母鸡蹲打盹：前爪收于胸下、身体紧凑微圆、眯眼缓呼吸、尾轻贴身侧。
    SleepLoaf,
    /// 后仰卷舌大哈欠：微抬头、双耳轻后折、大幅张嘴配卷舌与微翘尾尖。
    YawnBig,
    /// 仰脸眯眼蹭手/轻飞机耳：微微侧倾抬头、双耳轻外压、闭眼惬意轻蹭与缓摆尾。
    PetNuzzle,
    /// 闭眼陶醉深踩奶：复用软垫毛毯、闭眼微低头满足感、前爪交替深踩与轻幅呼噜呼吸。
    KneadBliss,
    /// 伏低翘臀盯鼠：胸低贴地、臀微抬蓄力、耳尖前竖、瞳孔聚焦、尾尖低频轻颤。
    WatchCrouch,
    /// 慢眨眼问号尾打招呼：温和抬头微歪头、慢眨眼周期、高举微勾尾与轻腮红。
    GreetBlink,
    /// 犯困摸鱼敲键盘：复用键盘道具与困倦情绪，半眯眼轻幅点头打盹、前爪懒散错拍轻点。
    TypeSleepy,
    /// 被拎起拉长面条猫：高悬空垂坠配偏大纵向拉伸、四肢放松下垂、呆萌微眯眼与轻晃尾。
    HeldLong,
}

impl PoseVariant {
    /// 全部已定义的第二姿态变体，便于遍历测试与后续变体池注册。
    pub const ALL: [PoseVariant; 9] = [
        PoseVariant::StretchBow,
        PoseVariant::SleepLoaf,
        PoseVariant::YawnBig,
        PoseVariant::PetNuzzle,
        PoseVariant::KneadBliss,
        PoseVariant::WatchCrouch,
        PoseVariant::GreetBlink,
        PoseVariant::TypeSleepy,
        PoseVariant::HeldLong,
    ];

    /// 预览多帧条带默认采样总时长（秒）。
    pub const fn default_span_secs(self) -> f32 {
        match self {
            PoseVariant::StretchBow => 1.6,
            PoseVariant::SleepLoaf => 3.2,
            PoseVariant::YawnBig => 1.6,
            PoseVariant::PetNuzzle => 2.6,
            PoseVariant::KneadBliss => 2.4,
            PoseVariant::WatchCrouch => 2.2,
            PoseVariant::GreetBlink => 2.8,
            PoseVariant::TypeSleepy => 3.2,
            PoseVariant::HeldLong => 2.8,
        }
    }

    /// 单帧代表性预览时刻（秒）。
    pub const fn default_preview_t(self) -> f32 {
        match self {
            PoseVariant::StretchBow => 0.80,
            PoseVariant::SleepLoaf => 0.80,
            PoseVariant::YawnBig => 0.80,
            PoseVariant::PetNuzzle => 0.65,
            PoseVariant::KneadBliss => 0.60,
            PoseVariant::WatchCrouch => 0.55,
            PoseVariant::GreetBlink => 1.40,
            PoseVariant::TypeSleepy => 1.60,
            PoseVariant::HeldLong => 0.70,
        }
    }
}

/// 采样 `ID-40` 高频动作的第二姿态变体；非有限或负时刻按 `0.0` 处理。
pub fn sample_pose_variant(variant: PoseVariant, t_sec: f32) -> Pose {
    let t = if t_sec.is_finite() {
        t_sec.max(0.0)
    } else {
        0.0
    };
    let smooth = |u: f32| {
        let x = u.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let mut pose = Pose::default();
    match variant {
        PoseVariant::StretchBow => {
            let k = (t * 1000.0 / STRETCH_BOW_MS as f32).clamp(0.0, 1.0);
            let (env, mid) = if k < 0.30 {
                (smooth(k / 0.30), 0.0)
            } else if k < 0.78 {
                (1.0, ((k - 0.30) / 0.48 * PI).sin())
            } else {
                (1.0 - smooth((k - 0.78) / 0.22), 0.0)
            };
            let tremble = (t * 26.0).sin() * 0.45 * mid;
            pose.mode = BodyMode::Stand;
            pose.emotion = Emotion::Happy;
            pose.spine_arch = -0.82 * env;
            pose.body_tilt = 21.0 * env;
            pose.body_squash = 1.0 - 0.06 * env;
            pose.body_dx = -14.0 * env + tremble * 0.5;
            pose.body_dy = 7.5 * env + tremble * 0.3;
            // 头部略后收微抬，让远伸贴地的双前爪清楚露在胸口前方，呈典型拜佛伸懒腰。
            pose.head_dx = -5.5 * env;
            pose.head_dy = 10.0 * env + tremble * 0.25;
            pose.head_tilt = -10.0 * env;
            pose.ear_l = -10.0 * env;
            pose.ear_r = 8.0 * env;
            pose.leg_dx = [46.0 * env, 37.0 * env, -12.0 * env, -8.0 * env];
            pose.tail_lift = 32.0 * env;
            pose.tail_wag = (28.0 + 6.0 * (t * 2.8).sin()) * env;
            pose.eye_open = 1.0 - 0.92 * env;
            pose.paw_spread = 0.85 * env;
            pose.blush = 0.5 + 0.18 * env;
            pose.fur_puff = 0.32 * env;
        }
        PoseVariant::SleepLoaf => {
            let breath = (t * TAU / 3.8).sin();
            pose.mode = BodyMode::Lie;
            pose.emotion = Emotion::Sleepy;
            pose.prop = Prop::None;
            pose.body_dx = -10.0;
            pose.body_dy = breath * 0.8;
            pose.body_squash = 1.08 + 0.03 * breath;
            pose.spine_arch = 0.50 + 0.05 * breath;
            pose.head_dx = -16.0;
            pose.head_dy = 4.8 + breath * 0.5;
            pose.head_tilt = -2.5 + breath * 0.8;
            pose.ear_l = -12.0;
            pose.ear_r = 12.0;
            pose.leg_dx = [-18.0, -18.0, 10.0, 10.0];
            pose.leg_lift = [2.2, 2.2, 0.0, 0.0];
            pose.tail_wag = (t * 0.9).sin() * 3.0;
            // 柔和弯月闭眼（< 0.12），呼吸全程保持安稳打盹神态；严格 fur_puff <= 0.50 避免炸毛毛刺。
            pose.eye_open = 0.07 + 0.015 * breath;
            pose.pupil_scale = 0.82;
            pose.blush = 0.62;
            pose.fur_puff = 0.44;
        }
        PoseVariant::YawnBig => {
            let k = (t * 1000.0 / YAWN_BIG_MS as f32).clamp(0.0, 1.0);
            let (env, mid) = if k < 0.28 {
                (smooth(k / 0.28), 0.0)
            } else if k < 0.72 {
                (1.0, ((k - 0.28) / 0.44 * PI).sin())
            } else {
                (1.0 - smooth((k - 0.72) / 0.28), 0.0)
            };
            let tremble = (t * 28.0).sin() * 0.6 * mid;
            pose.mode = BodyMode::Sit;
            pose.emotion = Emotion::Sleepy;
            pose.body_dx = -4.0 * env;
            pose.body_dy = 2.0 * env;
            pose.body_squash = 1.0;
            pose.spine_arch = 0.24 * env;
            pose.body_tilt = -4.0 * env;
            pose.head_dx = -2.5 * env;
            pose.head_dy = 4.5 * env + tremble * 0.3;
            pose.head_tilt = -14.0 * env + tremble;
            pose.ear_l = -26.0 * env;
            pose.ear_r = 22.0 * env;
            pose.eye_open = 1.0 - env;
            pose.mouth_open = (0.94 * env + 0.06 * mid).clamp(0.0, 1.0);
            pose.tongue_out = (0.92 * env + 0.08 * mid).clamp(0.0, 1.0);
            pose.paw_spread = 0.72 * env;
            pose.tail_lift = -10.0 * env;
            pose.tail_wag = (16.0 + 4.0 * mid) * env;
            pose.blush = 0.5 + 0.16 * env;
            pose.fur_puff = 0.28 * env;
        }
        PoseVariant::PetNuzzle => {
            let phase = t * TAU / 2.6;
            let sway = phase.sin();
            let bob = (phase * 2.0).sin();
            pose.mode = BodyMode::Sit;
            pose.emotion = Emotion::Happy;
            pose.body_dx = -3.0 + sway * 1.8;
            pose.body_dy = 1.8 + bob * 0.6;
            pose.body_squash = 0.99 + 0.02 * bob;
            pose.spine_arch = 0.14 + 0.04 * bob;
            pose.body_tilt = -4.5 + sway * 2.2;
            // 微微仰脸侧倾迎向掌心，双耳轻外压呈享受抚摸的轻飞机耳。
            pose.head_dx = 2.5 + sway * 3.0;
            pose.head_dy = 4.0 + bob * 1.1;
            pose.head_tilt = -9.5 - sway * 3.5;
            pose.ear_l = -26.0 + sway * 2.0;
            pose.ear_r = 24.0 - sway * 2.0;
            pose.eye_open = 0.08;
            pose.blush = 0.92;
            pose.paw_spread = 0.28;
            pose.tail_lift = -5.0 + (t * 1.4).sin() * 2.5;
            pose.tail_wag = (t * 2.2).sin() * 14.0;
            pose.fur_puff = 0.34;
        }
        PoseVariant::KneadBliss => {
            let phase = t * TAU / 2.4;
            let near_wave = phase.sin();
            let far_wave = (phase + PI).sin();
            let press = (-near_wave).max(0.0).max((-far_wave).max(0.0));
            let breath = (t * TAU / 3.0).sin();
            let purr = (t * 24.0).sin() * 0.25;
            pose.mode = BodyMode::Sit;
            pose.prop = Prop::Blanket;
            pose.emotion = Emotion::Happy;
            pose.eye_open = 0.06;
            pose.blush = 0.85;
            pose.gaze_x = 0.0;
            pose.gaze_y = 0.45;
            pose.paw_lift = [near_wave.max(0.0) * 6.8, far_wave.max(0.0) * 6.8];
            pose.paw_spread = 0.35 + 0.55 * press;
            pose.body_squash = 0.96 - 0.06 * press + 0.018 * breath;
            pose.spine_arch = 0.16 + 0.08 * press + 0.03 * breath;
            pose.body_tilt = 5.5 + 2.8 * press;
            pose.body_dy = 2.5 + 2.2 * press + 0.5 * breath;
            pose.head_dx = 2.0 + 1.2 * press;
            pose.head_dy = 6.5 + 2.8 * press + 0.4 * breath;
            pose.head_tilt = 6.5 + (phase * 0.5).sin() * 5.5 + purr;
            pose.ear_l = -14.0 + (phase * 0.5).sin() * 2.0;
            pose.ear_r = 14.0 - (phase * 0.5).sin() * 2.0;
            pose.tail_lift = 2.0 + (t * 1.1).sin() * 2.0;
            pose.tail_wag = (t * 1.3).sin() * 6.0;
            pose.fur_puff = 0.40;
        }
        PoseVariant::WatchCrouch => {
            let wiggle = (t * TAU / 2.2).sin();
            let tip_twitch = (t * 11.0).sin() * (0.35 + 0.65 * (t * 1.6).sin().abs());
            pose.mode = BodyMode::Stand;
            pose.emotion = Emotion::Curious;
            pose.body_squash = 0.83 + 0.015 * wiggle;
            pose.spine_arch = -0.52;
            pose.body_tilt = 15.0;
            pose.body_dx = -4.0 + wiggle * 0.6;
            pose.body_dy = 10.5;
            // 胸低贴地、头保持水平前锁、耳尖前竖、大瞳孔盯鼠。
            pose.head_dx = 1.5;
            pose.head_dy = 11.5;
            pose.head_tilt = -8.5;
            pose.ear_l = 12.0;
            pose.ear_r = -4.0;
            pose.eye_open = 1.0;
            pose.pupil_scale = 1.38;
            pose.gaze_x = 0.82;
            pose.gaze_y = 0.12;
            pose.leg_dx = [-4.0, -3.5, -10.0, -8.0];
            pose.paw_spread = 0.42;
            pose.tail_lift = 10.0;
            pose.tail_wag = tip_twitch * 18.0;
            pose.blush = 0.22;
            pose.fur_puff = 0.30;
        }
        PoseVariant::GreetBlink => {
            let span = PoseVariant::GreetBlink.default_span_secs();
            let u = (t / span).fract();
            let phase = t * TAU / span;
            let breath = phase.sin();
            // 慢眨眼周期：中段柔和闭合为亲昵弯月，再缓缓回睁。
            let blink = if !(0.22..0.78).contains(&u) {
                0.0
            } else if u < 0.50 {
                smooth((u - 0.22) / 0.28)
            } else {
                1.0 - smooth((u - 0.50) / 0.28)
            };
            pose.mode = BodyMode::Stand;
            pose.emotion = Emotion::Happy;
            pose.body_dx = -4.0;
            pose.body_dy = 2.5 - 0.6 * blink;
            pose.body_squash = 1.02 + 0.02 * breath;
            pose.spine_arch = 0.12 + 0.03 * blink;
            pose.body_tilt = -4.0 - 1.0 * blink;
            pose.head_dx = 1.0;
            pose.head_dy = 3.0 - 1.0 * blink;
            pose.head_tilt = -6.5 - 3.0 * blink + breath * 2.5;
            pose.ear_l = -8.0 - 4.0 * blink;
            pose.ear_r = 8.0 + 4.0 * blink;
            pose.eye_open = 1.0 - 0.94 * blink;
            pose.pupil_scale = 1.15;
            pose.gaze_x = 0.15;
            pose.gaze_y = -0.05;
            pose.tail_lift = 25.0 + 3.0 * blink;
            pose.tail_wag = 18.0 + (phase * 1.5).sin() * 8.0;
            pose.blush = 0.72 + 0.14 * blink;
            pose.fur_puff = 0.26;
        }
        PoseVariant::TypeSleepy => {
            let span = PoseVariant::TypeSleepy.default_span_secs();
            let phase = t * TAU / span;
            let nod = 0.5 - 0.5 * phase.cos();
            let breath = (t * TAU / 4.0).sin();
            let tap_l = (t * 2.6 - PI * 0.85).sin().max(0.0) * 3.2;
            let tap_r = (t * 2.6 + 0.4).sin().max(0.0) * 2.0;
            pose.mode = BodyMode::Sit;
            pose.prop = Prop::Keyboard;
            pose.emotion = Emotion::Sleepy;
            pose.body_dx = -4.5;
            pose.body_dy = 2.0 + 1.1 * nod + 0.35 * breath;
            pose.body_squash = 0.95 - 0.03 * nod + 0.015 * breath;
            pose.spine_arch = 0.30 + 0.10 * nod;
            pose.body_tilt = 7.5 + 3.0 * nod;
            pose.head_dx = 3.5 + 1.5 * nod;
            pose.head_dy = 4.8 + 3.2 * nod + 0.3 * breath;
            pose.head_tilt = 7.0 + 5.5 * nod;
            pose.ear_l = -14.0 - 4.0 * nod;
            pose.ear_r = 12.0 + 3.0 * nod;
            pose.eye_open = 0.42 - 0.18 * nod;
            pose.pupil_scale = 0.86;
            pose.gaze_x = 0.0;
            pose.gaze_y = 0.72;
            pose.paw_lift = [tap_l, tap_r];
            pose.paw_spread = 0.12;
            pose.tail_wag = (t * 1.1).sin() * 3.5;
            pose.blush = 0.58;
            pose.fur_puff = 0.34;
        }
        PoseVariant::HeldLong => {
            let span = PoseVariant::HeldLong.default_span_secs();
            let phase = t * TAU / span;
            let sway = phase.sin();
            let stretch = (phase * 2.0).cos();
            pose.mode = BodyMode::Stand;
            pose.prop = Prop::None;
            pose.emotion = Emotion::Curious;
            // 保持略低于 1.0 的高悬空垂坠，让四肢下垂同时保留轻晃尾与躯干拉长的自然衔接。
            pose.dangle = 0.88;
            pose.body_squash = 1.44 + 0.03 * sway.abs();
            pose.spine_arch = -0.06;
            pose.body_tilt = -12.0 + sway * 1.5;
            pose.body_dx = 2.0 + sway * 1.0;
            pose.body_dy = 15.5 - 0.8 * stretch;
            pose.head_dx = -14.0;
            pose.head_dy = -6.0 + 0.6 * stretch;
            pose.head_tilt = 5.0 + sway * 3.0;
            pose.ear_l = -16.0;
            pose.ear_r = 14.0;
            pose.eye_open = 0.54 - 0.12 * sway.abs();
            pose.pupil_scale = 0.96;
            pose.gaze_x = 0.10 * sway;
            pose.gaze_y = 0.08;
            pose.paw_spread = 0.25;
            pose.tail_lift = -10.0;
            pose.tail_wag = sway * 16.0;
            pose.blush = 0.55;
            pose.fur_puff = 0.20;
        }
    }
    pose
}
