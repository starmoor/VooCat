//! 退出演出状态机（`Depart`）：点托盘/窗口退出时播放约 1.35s 的离场动画（支持小木门、猫窝、纸箱三种主题），并设 2.0s 硬超时兜底。
//! 子模块导航：三套退出主题姿态采样 `poses`；阶段步进与硬超时单元测试 `tests`。

use crate::{
    pose::{BodyMode, Emotion, Pose},
    stage_prop::{PropKind, PropPhase, StageProp},
    time::MonoMs,
};

mod poses;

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
}

fn smoothstep(u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests;
