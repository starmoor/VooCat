//! 2D 猫骨骼类型定义（`LegRig`、`RigPose`）与坐标/状态查询辅助方法。

use crate::pose::{Collar, Emotion, Pose, Prop};

use super::{CANVAS, Physique, dart_intensity_of};

/// 两条关节骨骼的腿：大腿根 -> 膝/肘 -> 爪尖。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LegRig {
    pub hip: [f32; 2],
    pub knee: [f32; 2],
    pub paw: [f32; 2],
    pub width: f32,
    pub paw_spread: f32,
    pub pad_vis: f32,
}

/// 统一 2D 猫骨骼姿态（右向局部坐标系，192×192 画布）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RigPose {
    // 脊椎与躯干包络
    pub pelvis: [f32; 2],
    pub chest: [f32; 2],
    pub neck: [f32; 2],
    pub head: [f32; 2],
    pub head_tilt: f32,
    pub body_squash: f32,
    pub torso_belly_drop: f32,
    pub torso_back_arch: f32,
    pub spine_stretch: f32,
    pub limb_stretch: f32,
    pub neck_stretch: f32,
    pub sit_blend: f32,
    pub lie_blend: f32,
    pub dangle: f32,

    // 四条两段式关节腿：[前近, 前远, 后近, 后远]
    pub legs: [LegRig; 4],

    // 四节点尾巴链：根 -> 中1 -> 中2 -> 尖
    pub tail: [[f32; 2]; 4],

    // 头部与表情细节
    pub ear_l: f32,
    pub ear_r: f32,
    pub eye_open: f32,
    pub eye_l: f32,
    pub eye_r: f32,
    pub brow_press: f32,
    pub brow_tilt: f32,
    pub lower_lid: f32,
    pub gaze_x: f32,
    pub gaze_y: f32,
    /// 屏幕坐标系下的水平视线（+1.0 看右，-1.0 看左），跨 `yaw = 0` 转身时不随镜像跳变。
    pub gaze_screen_x: f32,
    pub blush: f32,
    pub pupil_scale: f32,
    pub tongue_out: f32,
    pub mouth_open: f32,
    pub lick_phase: f32,
    pub fur_puff: f32,
    pub cover_eyes: f32,
    pub cover_peek: f32,
    pub face_groom: f32,
    pub hind_antenna: f32,

    pub ground_alpha: f32,
    pub landing_dust: f32,
    pub panic_run: f32,
    pub dizzy: f32,
    pub dizzy_phase: f32,

    // 连续朝向缩放（+1.0 朝右，-1.0 朝左；头 -> 躯干 -> 尾错峰转身）
    pub facing_scale: f32,
    pub head_yaw: f32,
    pub tail_yaw: f32,
    // 离散状态
    pub emotion: Emotion,
    pub collar: Collar,
    pub flip: bool,
    pub prop: Prop,
    /// 当前正在舞台上呈现的统一道具及生命周期阶段（`World` 推进或由 `Pose::prop` 衍生）。
    pub stage_prop: Option<crate::stage_prop::StageProp>,
    pub landing_surface: crate::pose::LandingSurface,
    /// 年龄成长与体型视觉比例因子（默认 `Physique::IDENTITY`）。
    pub physique: Physique,
}

impl Default for RigPose {
    fn default() -> Self {
        Self::from_pose(&Pose::default())
    }
}

impl RigPose {
    /// 按抽象 `Pose` 与年龄/体型比例因子构造骨骼姿态。
    pub fn from_pose_with_physique(raw: &Pose, physique: Physique) -> Self {
        Self::from_pose(raw).with_physique(physique)
    }

    /// 为已有骨骼姿态附加年龄/体型视觉比例因子。
    pub fn with_physique(mut self, physique: Physique) -> Self {
        self.physique = physique.sanitized();
        self
    }

    /// 返回当前生效的舞台道具（优先取 `stage_prop`，未显式写入时回退到 `prop`）。
    pub const fn effective_stage_prop(&self) -> Option<crate::stage_prop::StageProp> {
        match self.stage_prop {
            Some(sp) => Some(sp),
            None => crate::stage_prop::StageProp::from_prop(self.prop),
        }
    }

    /// 举起的近侧后腿爪尖在目标画布（如 192×288 整窗）中的实时坐标，供信号波纹对齐。
    pub fn antenna_paw_tip(&self, origin: (f32, f32)) -> (f32, f32) {
        let raw = self.legs[2].paw;
        let x = CANVAS * 0.5 + (raw[0] - CANVAS * 0.5) * self.facing_scale;
        (origin.0 + x, origin.1 + raw[1])
    }

    /// 任一朝向通道（头、躯干、尾）正处于左右转身过渡中，或彼此朝向尚未对齐。
    pub fn is_turning(&self) -> bool {
        let (body, head, tail) = (self.facing_scale, self.head_yaw, self.tail_yaw);
        body.abs() < 0.999
            || head.abs() < 0.999
            || tail.abs() < 0.999
            || (body < 0.0) != (head < 0.0)
            || (body < 0.0) != (tail < 0.0)
    }

    /// 头部中心在猫 192×192 局部画布中的坐标（已考虑头部转身偏航）。
    pub fn head_in_canvas(&self) -> (f32, f32) {
        let x = CANVAS * 0.5 + (self.head[0] - CANVAS * 0.5) * self.head_yaw;
        (x, self.head[1])
    }

    /// 高拉长「窜（Dart）」视觉强度（0.0..=1.0），驱动耳贴脑后、直尾拖后与速度线。
    pub fn dart_intensity(&self) -> f32 {
        dart_intensity_of(self.spine_stretch, self.limb_stretch)
    }
}
