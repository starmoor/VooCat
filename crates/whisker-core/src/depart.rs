//! 退出演出状态机（`Depart`）：点托盘/窗口退出时播放约 1.35s 的离场动画（支持小木门、猫窝、纸箱三种主题），并设 2.0s 硬超时兜底。

use std::f32::consts::{PI, TAU};

use crate::{
    pose::{BodyMode, Emotion, Pose},
    stage_prop::{PropKind, PropPhase, StageProp},
    time::MonoMs,
};

/// 完整离场演出时长（毫秒，落在 `1.2–1.5s` 区间内）。
pub const DEPART_TOTAL_MS: u64 = 1350;
/// 退出演出硬超时（毫秒）：即便帧步长卡顿或掉帧，按墙上单调时钟超过 2.0s 也会强制收尾退出。
pub const DEPART_HARD_TIMEOUT_MS: u64 = 2000;
/// 门框右侧内沿在猫 192×192 局部画布中的 X 坐标（猫身超过此线即被门框裁切）。
pub const DOOR_CLIP_X: f32 = 166.0;
/// 判定猫已完全钻入道具内的骨盆局部 X 阈值（含完整尾巴均已收进道具内）。
pub const DOOR_CAT_HIDDEN_PELVIS_X: f32 = 212.0;

const DOOR_POP_IN_MS: u64 = 200;
const DOOR_OPEN_END_MS: u64 = 380;
const CAT_ENTER_END_MS: u64 = 980;
const DOOR_CLOSE_END_MS: u64 = 1140;

const BED_POP_IN_MS: u64 = 220;
const BED_STEP_END_MS: u64 = 520;
const BED_TUCK_END_MS: u64 = 1040;

const BOX_POP_IN_MS: u64 = 200;
const BOX_OPEN_END_MS: u64 = 360;
const BOX_DIVE_END_MS: u64 = 920;
const BOX_CLOSE_END_MS: u64 = 1140;

/// 单拍步进上限，防止单帧尖刺直接跳过整段离场动画（硬超时仍由 `now - started_at` 兜底）。
const MAX_DEPART_DT_MS: u64 = 250;

/// 退出演出可选视觉主题（`ID-30`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DepartTheme {
    /// 默认暖色小木门（推门步入并轻声合门）。
    #[default]
    Door,
    /// 软边毛毡猫窝（步入蜷缩盖被小睡后柔和收起）。
    CatBed,
    /// 瓦楞纸箱（箱盖敞开、纵身钻入后盒盖合拢）。
    CardboardBox,
}

impl DepartTheme {
    /// 按标识字符串解析主题名称（供 CLI 预览或配置解析使用）。
    pub fn from_str_id(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "door" | "depart" => Some(Self::Door),
            "bed" | "cat-bed" | "catbed" | "nest" | "depart-bed" => Some(Self::CatBed),
            "box" | "cardboard" | "cardboard-box" | "cardboardbox" | "depart-box" => {
                Some(Self::CardboardBox)
            }
            _ => None,
        }
    }

    /// 对应的舞台道具类型。
    pub const fn prop_kind(self) -> PropKind {
        match self {
            Self::Door => PropKind::Door,
            Self::CatBed => PropKind::DepartBed,
            Self::CardboardBox => PropKind::DepartBox,
        }
    }

    /// 按可选本地小时（`0..=23`）与确定性种子选择退出主题（零 OS 依赖、不直接读系统时钟）。
    /// 夜间（`22..=23` 或 `0..=5`）倾向钻猫窝，白天倾向小木门与纸箱，无时段信息时三者均等随机。
    pub fn pick(local_hour: Option<u8>, seed: u64) -> Self {
        let mut s = seed ^ 0x9E37_79B9_7F4A_7C15;
        let roll = (crate::xorshift64(&mut s) % 100) as u8;
        match local_hour.map(|h| h % 24) {
            Some(h) if !(6..22).contains(&h) => {
                if roll < 70 {
                    Self::CatBed
                } else if roll < 85 {
                    Self::Door
                } else {
                    Self::CardboardBox
                }
            }
            Some(_) => {
                if roll < 45 {
                    Self::Door
                } else if roll < 85 {
                    Self::CardboardBox
                } else {
                    Self::CatBed
                }
            }
            None => match roll % 3 {
                0 => Self::Door,
                1 => Self::CatBed,
                _ => Self::CardboardBox,
            },
        }
    }
}

/// 正在播放中的退出离场演出状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepartState {
    started_at: MonoMs,
    elapsed_ms: u64,
    reason: String,
    facing_left: bool,
    theme: DepartTheme,
}

impl DepartState {
    /// 启动一次默认小木门离场演出。
    pub fn new(started_at: MonoMs, reason: String, facing_left: bool) -> Self {
        Self::with_theme(started_at, reason, facing_left, DepartTheme::Door)
    }

    /// 启动一次指定主题的离场演出。
    pub fn with_theme(
        started_at: MonoMs,
        reason: String,
        facing_left: bool,
        theme: DepartTheme,
    ) -> Self {
        Self {
            started_at,
            elapsed_ms: 0,
            reason,
            facing_left,
            theme,
        }
    }

    /// 构造默认小木门主题指定毫秒进度的快照（供 `voocat render --pose depart` 预览条带使用）。
    pub fn at_ms(elapsed_ms: u64, facing_left: bool) -> Self {
        Self::at_ms_with_theme(elapsed_ms, facing_left, DepartTheme::Door)
    }

    /// 构造指定主题与毫秒进度的快照（供 CLI 预览与渲染测试直触）。
    pub fn at_ms_with_theme(elapsed_ms: u64, facing_left: bool, theme: DepartTheme) -> Self {
        Self {
            started_at: MonoMs(0),
            elapsed_ms: elapsed_ms.min(DEPART_TOTAL_MS),
            reason: String::new(),
            facing_left,
            theme,
        }
    }

    /// 触发本次退出的原因文本。
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// 已推进的演出毫秒数。
    pub const fn elapsed_ms(&self) -> u64 {
        self.elapsed_ms
    }

    /// 演出期间锁定的朝向（与触发退出瞬间一致，避免突兀 180° 翻转）。
    pub const fn facing_left(&self) -> bool {
        self.facing_left
    }

    /// 本次退出演出使用的主题。
    pub const fn theme(&self) -> DepartTheme {
        self.theme
    }

    /// 推进一拍演出；达到 `1.35s` 正常结束或超过 `2.0s` 硬超时时返回 `true`。
    pub fn tick(&mut self, now: MonoMs, dt_ms: u64) -> bool {
        self.elapsed_ms = self.elapsed_ms.saturating_add(dt_ms.min(MAX_DEPART_DT_MS));
        self.elapsed_ms >= DEPART_TOTAL_MS
            || now.0.saturating_sub(self.started_at.0) >= DEPART_HARD_TIMEOUT_MS
    }

    /// 计算此刻舞台道具的生命周期阶段。
    /// - `Door` / `CardboardBox`：`Active(open)` 中 `open ∈ [0, 1]` 表示门扇或箱盖开合度；
    /// - `CatBed`：`Active(tuck)` 中 `tuck ∈ [0, 1]` 表示蜷入盖被进度。
    pub fn stage_prop(&self) -> StageProp {
        let e = self.elapsed_ms;
        let phase = match self.theme {
            DepartTheme::Door => {
                if e < DOOR_POP_IN_MS {
                    PropPhase::Entering(e as f32 / DOOR_POP_IN_MS as f32)
                } else if e < DOOR_OPEN_END_MS {
                    let u =
                        (e - DOOR_POP_IN_MS) as f32 / (DOOR_OPEN_END_MS - DOOR_POP_IN_MS) as f32;
                    PropPhase::Active(smoothstep(u))
                } else if e < CAT_ENTER_END_MS {
                    PropPhase::Active(1.0)
                } else if e < DOOR_CLOSE_END_MS {
                    let u = (e - CAT_ENTER_END_MS) as f32
                        / (DOOR_CLOSE_END_MS - CAT_ENTER_END_MS) as f32;
                    PropPhase::Active(1.0 - smoothstep(u))
                } else {
                    let u = (e - DOOR_CLOSE_END_MS) as f32
                        / (DEPART_TOTAL_MS - DOOR_CLOSE_END_MS) as f32;
                    PropPhase::Exiting(u.clamp(0.0, 1.0))
                }
            }
            DepartTheme::CatBed => {
                if e < BED_POP_IN_MS {
                    PropPhase::Entering(e as f32 / BED_POP_IN_MS as f32)
                } else if e < BED_STEP_END_MS {
                    PropPhase::Active(0.0)
                } else if e < BED_TUCK_END_MS {
                    let u =
                        (e - BED_STEP_END_MS) as f32 / (BED_TUCK_END_MS - BED_STEP_END_MS) as f32;
                    PropPhase::Active(smoothstep(u))
                } else {
                    let u =
                        (e - BED_TUCK_END_MS) as f32 / (DEPART_TOTAL_MS - BED_TUCK_END_MS) as f32;
                    PropPhase::Exiting(u.clamp(0.0, 1.0))
                }
            }
            DepartTheme::CardboardBox => {
                if e < BOX_POP_IN_MS {
                    PropPhase::Entering(e as f32 / BOX_POP_IN_MS as f32)
                } else if e < BOX_OPEN_END_MS {
                    let u = (e - BOX_POP_IN_MS) as f32 / (BOX_OPEN_END_MS - BOX_POP_IN_MS) as f32;
                    PropPhase::Active(smoothstep(u))
                } else if e < BOX_DIVE_END_MS {
                    PropPhase::Active(1.0)
                } else if e < BOX_CLOSE_END_MS {
                    let u =
                        (e - BOX_DIVE_END_MS) as f32 / (BOX_CLOSE_END_MS - BOX_DIVE_END_MS) as f32;
                    PropPhase::Active(1.0 - smoothstep(u))
                } else {
                    let u =
                        (e - BOX_CLOSE_END_MS) as f32 / (DEPART_TOTAL_MS - BOX_CLOSE_END_MS) as f32;
                    PropPhase::Exiting(u.clamp(0.0, 1.0))
                }
            }
        };
        StageProp {
            kind: self.theme.prop_kind(),
            phase,
        }
    }

    /// 生成此刻猫咪的离场姿态（按主题分支，避免共用生硬动作）。
    pub fn pose(&self, base: &Pose) -> Pose {
        let mut pose = *base;
        pose.mode = BodyMode::Stand;
        pose.flip = self.facing_left;
        pose.emotion = Emotion::Happy;
        pose.eye_open = 1.0;
        pose.gaze_x = 0.45;
        pose.gaze_y = 0.0;
        pose.cover_eyes = 0.0;
        pose.cover_peek = 0.0;
        pose.face_groom = 0.0;
        pose.hind_antenna = 0.0;
        pose.mouth_open = 0.0;
        pose.fur_puff = 0.0;
        pose.panic_run = 0.0;
        pose.dizzy = 0.0;
        pose.dizzy_phase = 0.0;
        pose.paw_lift = [0.0; 2];

        match self.theme {
            DepartTheme::Door => self.apply_door_pose(&mut pose),
            DepartTheme::CatBed => self.apply_cat_bed_pose(&mut pose),
            DepartTheme::CardboardBox => self.apply_cardboard_box_pose(&mut pose),
        }
        pose
    }

    fn apply_door_pose(&self, pose: &mut Pose) {
        let e = self.elapsed_ms;
        if e < DOOR_OPEN_END_MS {
            let back = smoothstep((e as f32 / 260.0).clamp(0.0, 1.0));
            let hop = (back * PI).sin();
            pose.body_dx = -14.0 * back;
            pose.body_dy = -4.0 * hop;
            pose.body_tilt = -3.0 * hop;
            pose.head_tilt = 5.0 * back;
            pose.ear_l = 8.0 * hop;
            pose.ear_r = 8.0 * hop;
            pose.tail_lift = 14.0 + 6.0 * back;
            pose.tail_wag = (e as f32 * 0.012).sin() * 12.0;
            pose.leg_dx = [-4.0 * hop, 4.0 * hop, 3.0 * hop, -3.0 * hop];
            pose.leg_lift = [3.0 * hop, 0.0, 0.0, 2.5 * hop];
        } else if e < CAT_ENTER_END_MS {
            let u = (e - DOOR_OPEN_END_MS) as f32 / (CAT_ENTER_END_MS - DOOR_OPEN_END_MS) as f32;
            let walk_u = smoothstep(u);
            let cycle = u * 3.1 * TAU;
            let stride = 8.5;
            let s = cycle.sin();
            // 钻门时微微低头收耳、压低一点重心，整只猫从门楣下方轻巧穿过。
            let duck = smoothstep((u / 0.35).clamp(0.0, 1.0));
            pose.body_dx = -14.0 + walk_u * 170.0;
            pose.body_dy = 4.5 * duck - s.abs() * 2.8;
            pose.body_squash = 1.0 - 0.10 * duck;
            pose.spine_arch = 0.16 * duck;
            pose.body_tilt = 5.0 * duck;
            pose.head_dy = 9.0 * duck - s.abs() * 1.2;
            pose.head_tilt = 3.0 * s;
            pose.ear_l = -14.0 * duck;
            pose.ear_r = -14.0 * duck;
            pose.leg_dx = [stride * s, -stride * s, -stride * s, stride * s];
            pose.leg_lift = [
                s.max(0.0) * 5.0,
                (-s).max(0.0) * 5.0,
                (-s).max(0.0) * 4.5,
                s.max(0.0) * 4.5,
            ];
            pose.tail_lift = 16.0 - 4.0 * duck;
            pose.tail_wag = (cycle * 0.5).sin() * 14.0;
        } else {
            // 猫已完全进入门内（骨盆 X > DOOR_CAT_HIDDEN_PELVIS_X），渲染层跳过绘制猫体。
            pose.body_dx = 172.0;
            pose.tail_lift = 12.0;
        }
    }

    fn apply_cat_bed_pose(&self, pose: &mut Pose) {
        let e = self.elapsed_ms;
        if e < BED_POP_IN_MS {
            let u = smoothstep((e as f32 / BED_POP_IN_MS as f32).clamp(0.0, 1.0));
            pose.body_dx = -8.0 * (1.0 - u);
            pose.head_tilt = 6.0 * u;
            pose.gaze_x = 0.35;
            pose.gaze_y = 0.45 * u;
            pose.tail_lift = 10.0;
            pose.tail_wag = (e as f32 * 0.01).sin() * 8.0;
        } else if e < BED_STEP_END_MS {
            let u = (e - BED_POP_IN_MS) as f32 / (BED_STEP_END_MS - BED_POP_IN_MS) as f32;
            let hop = (u * PI).sin();
            pose.body_dx = -10.0 * smoothstep(u);
            pose.body_dy = -5.5 * hop + 3.0 * u;
            pose.body_squash = 1.0 - 0.08 * u;
            pose.head_dy = 3.0 * u;
            pose.head_tilt = 5.0 * (1.0 - u);
            pose.gaze_x = 0.2 * (1.0 - u);
            pose.gaze_y = 0.55;
            pose.leg_dx = [5.0 * hop, -3.5 * hop, -4.0 * hop, 3.0 * hop];
            pose.leg_lift = [4.5 * hop, 0.0, 0.0, 3.5 * hop];
            pose.tail_lift = 8.0 * (1.0 - u);
        } else if e < BED_TUCK_END_MS {
            let u = (e - BED_STEP_END_MS) as f32 / (BED_TUCK_END_MS - BED_STEP_END_MS) as f32;
            let s = smoothstep(u);
            pose.mode = BodyMode::Lie;
            pose.emotion = Emotion::Sleepy;
            pose.body_dx = -10.0;
            pose.body_dy = 2.0 + 3.5 * s;
            pose.body_squash = 0.96 - 0.05 * s;
            pose.spine_arch = 0.14 * s;
            pose.head_dy = 2.0 + 3.5 * s;
            pose.head_tilt = 4.0 * s;
            pose.eye_open = (1.0 - s * 1.4).clamp(0.0, 1.0);
            pose.gaze_x = 0.0;
            pose.gaze_y = 0.35 * (1.0 - s);
            pose.blush = 0.55 * s;
            pose.tail_wag = (1.0 - s) * 6.0;
            pose.fur_puff = 0.22 * s;
        } else {
            // 猫已完全盖好小被子蜷在窝内，退场阶段由柔和收起的猫窝独自完成。
            pose.mode = BodyMode::Lie;
            pose.body_dx = 172.0;
            pose.eye_open = 0.0;
        }
    }

    fn apply_cardboard_box_pose(&self, pose: &mut Pose) {
        let e = self.elapsed_ms;
        if e < BOX_OPEN_END_MS {
            // 纸箱弹出并掀盖时，猫退半步压低重心准备欢快跃入。
            let u = smoothstep((e as f32 / BOX_OPEN_END_MS as f32).clamp(0.0, 1.0));
            let crouch = smoothstep(((e.saturating_sub(140)) as f32 / 220.0).clamp(0.0, 1.0));
            pose.emotion = Emotion::Curious;
            pose.body_dx = -10.0 * u;
            pose.body_dy = 5.0 * crouch;
            pose.body_squash = 1.0 - 0.16 * crouch;
            pose.spine_arch = -0.18 * crouch;
            pose.body_tilt = 6.0 * crouch;
            pose.head_dy = 3.5 * crouch;
            pose.head_tilt = -5.0 * crouch;
            pose.ear_l = -10.0 * crouch;
            pose.ear_r = 10.0 * crouch;
            pose.gaze_x = 0.65;
            pose.gaze_y = -0.15 * crouch;
            pose.pupil_scale = 1.24;
            pose.tail_lift = 14.0;
            pose.tail_wag = (e as f32 * 0.018).sin() * 16.0;
        } else if e < BOX_DIVE_END_MS {
            // 纵身一跃划出小抛物线，轻巧落进纸箱内。
            let u = (e - BOX_OPEN_END_MS) as f32 / (BOX_DIVE_END_MS - BOX_OPEN_END_MS) as f32;
            let arc = (u * PI).sin();
            let drop = smoothstep(((u - 0.55) / 0.45).clamp(0.0, 1.0));
            pose.body_dx = -10.0 + smoothstep(u) * 26.0;
            pose.body_dy = -8.5 * arc + 22.0 * drop;
            pose.body_squash = 1.0 + 0.08 * arc - 0.16 * drop;
            pose.body_tilt = -12.0 * (1.0 - 2.0 * u);
            pose.head_dy = 8.0 * drop;
            pose.head_tilt = -6.0 * (1.0 - 1.8 * u);
            pose.ear_l = -12.0 * arc;
            pose.ear_r = 12.0 * arc;
            pose.leg_dx = [9.0 * arc, 7.5 * arc, -8.5 * arc, -7.0 * arc];
            pose.leg_lift = [8.5 * arc, 7.0 * arc, 5.0 * arc, 4.0 * arc];
            pose.paw_spread = 0.6 * arc;
            pose.tail_lift = 18.0 * arc + 6.0;
            pose.tail_wag = (u * TAU).sin() * 14.0;
            pose.gaze_x = 0.5;
            pose.gaze_y = 0.45 * drop;
        } else {
            // 猫已完全钻进纸箱，由前景纸箱合盖并收起。
            pose.body_dx = 172.0;
            pose.tail_lift = 8.0;
        }
    }
}

fn smoothstep(u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depart_completes_around_1350ms_and_cycles_door_phases() {
        let mut d = DepartState::new(MonoMs(1000), "menu".into(), false);
        assert_eq!(d.theme(), DepartTheme::Door);
        assert!(matches!(d.stage_prop().phase, PropPhase::Entering(_)));

        assert!(!d.tick(MonoMs(1100), 100));
        assert!(matches!(d.stage_prop().phase, PropPhase::Entering(_)));

        assert!(!d.tick(MonoMs(1300), 200)); // 300ms: swinging open
        assert!(matches!(d.stage_prop().phase, PropPhase::Active(o) if o > 0.2 && o < 1.0));

        assert!(!d.tick(MonoMs(1550), 250)); // 550ms: wide open, cat walking in
        assert_eq!(d.stage_prop().phase, PropPhase::Active(1.0));

        assert!(!d.tick(MonoMs(2050), 250)); // 800ms
        assert!(!d.tick(MonoMs(2280), 230)); // 1030ms: closing
        assert!(matches!(d.stage_prop().phase, PropPhase::Active(o) if o < 1.0));

        assert!(!d.tick(MonoMs(2480), 200)); // 1230ms: exiting
        assert!(matches!(d.stage_prop().phase, PropPhase::Exiting(_)));

        assert!(d.tick(MonoMs(2650), 200)); // 1430ms >= 1350ms -> done
    }

    #[test]
    fn depart_cat_bed_and_cardboard_box_cycle_phases_and_hide_cat() {
        for (theme, kind) in [
            (DepartTheme::CatBed, PropKind::DepartBed),
            (DepartTheme::CardboardBox, PropKind::DepartBox),
        ] {
            let mut d = DepartState::with_theme(MonoMs(0), "menu".into(), false, theme);
            assert_eq!(d.theme(), theme);
            assert_eq!(d.stage_prop().kind, kind);
            assert!(matches!(d.stage_prop().phase, PropPhase::Entering(_)));

            let mut saw_active = false;
            let mut saw_exiting = false;
            let mut now = 0u64;
            let mut done = false;
            for _ in 0..20 {
                now += 100;
                done = d.tick(MonoMs(now), 100);
                match d.stage_prop().phase {
                    PropPhase::Active(_) => saw_active = true,
                    PropPhase::Exiting(_) => saw_exiting = true,
                    PropPhase::Entering(_) => {}
                }
                if done {
                    break;
                }
            }
            assert!(done && saw_active && saw_exiting, "theme={theme:?}");

            let end_rig = crate::rig::RigPose::from_pose(
                &DepartState::at_ms_with_theme(1200, false, theme).pose(&Pose::default()),
            );
            assert!(
                end_rig.pelvis[0] > DOOR_CAT_HIDDEN_PELVIS_X,
                "theme={theme:?} 结束退场前应隐藏猫体"
            );
        }
    }

    #[test]
    fn depart_theme_pick_respects_night_day_and_str_id() {
        assert_eq!(DepartTheme::from_str_id("door"), Some(DepartTheme::Door));
        assert_eq!(
            DepartTheme::from_str_id("depart-bed"),
            Some(DepartTheme::CatBed)
        );
        assert_eq!(
            DepartTheme::from_str_id("cardboard-box"),
            Some(DepartTheme::CardboardBox)
        );
        assert_eq!(DepartTheme::from_str_id("unknown"), None);

        let mut night_bed = 0usize;
        let mut day_bed = 0usize;
        for seed in 0..200u64 {
            if DepartTheme::pick(Some(23), seed) == DepartTheme::CatBed {
                night_bed += 1;
            }
            if DepartTheme::pick(Some(14), seed) == DepartTheme::CatBed {
                day_bed += 1;
            }
        }
        assert!(
            night_bed > 110 && day_bed < 60,
            "夜间应明显倾向猫窝：night={night_bed}, day={day_bed}"
        );
        // 无时段信息时 200 个种子应覆盖全部三种主题。
        let mut seen = [false; 3];
        for seed in 0..200u64 {
            match DepartTheme::pick(None, seed) {
                DepartTheme::Door => seen[0] = true,
                DepartTheme::CatBed => seen[1] = true,
                DepartTheme::CardboardBox => seen[2] = true,
            }
        }
        assert!(seen.into_iter().all(|v| v));
    }

    #[test]
    fn depart_enforces_2s_hard_timeout_on_stall() {
        let mut d = DepartState::new(MonoMs(500), "tray".into(), true);
        // 即使单拍 dt_ms 很小（如主循环卡顿后仅送入一小步），墙上单调时钟到 2.0s 立刻结束。
        assert!(!d.tick(MonoMs(2499), 16));
        assert!(d.tick(MonoMs(2500), 16));
    }

    #[test]
    fn depart_hides_cat_once_door_starts_closing() {
        let d = DepartState::at_ms(1020, false);
        let rig = crate::rig::RigPose::from_pose(&d.pose(&Pose::default()));
        assert!(rig.pelvis[0] > DOOR_CAT_HIDDEN_PELVIS_X);
    }
}
