//! 2D 主动布娃娃骨骼系统（Active Ragdoll）与惯性融合混合器，含 2-Bone IK 四肢与弹簧过渡。
//! - 统一站、坐、趴、伸懒腰、扑、竖腿舔毛与悬空拖拽到同一套 2D 骨骼关节空间；
//! - 四肢采用 2-Bone 解析逆运动学（IK）自动求解膝/肘弯曲，告别僵硬直棍腿；
//! - 动作中途切换时保留全部关节位置与速度（Inertialization），绝不突兀回弹；
//! - 支持可变刚度（布娃娃垂腿/睡眠松弛）、窗口加减速惯性拖尾、落地/摸头冲量与连续转身。
//!
//! 子模块导航：骨骼类型与查询 `types`、2-Bone IK 与几何辅助 `ik`、弹簧惯性混合器 `blender`、年龄体型比例 `physique`。

use crate::pose::{BodyMode, HEAD_CENTER, HEAD_CENTER_LIE, HEAD_CENTER_SIT, Pose};

mod blender;
mod ik;
mod physique;
mod types;
pub use blender::RigBlender;
use ik::{build_legs, build_tail, rotate_pt};
pub use physique::{DEFAULT_WEIGHT, Physique};
pub use types::{LegRig, RigPose};
/// 画布边长与脚底线，与 `whisker_render::cat` 一致。
const CANVAS: f32 = 192.0;
const GROUND: f32 = 150.0;
const BODY_PIVOT: (f32, f32) = (88.0, 150.0);
const NECK_PIVOT: (f32, f32) = (118.0, 92.0);
const TORSO_TILT_PIVOT: (f32, f32) = (92.0, 112.0);

impl RigPose {
    /// 把抽象 `Pose` 解析为统一 2D 骨骼坐标。
    pub fn from_pose(raw: &Pose) -> Self {
        let p = raw.sanitized();
        // 竖腿舔毛时视线锁定在猫自身局部坐标系的大腿位置，不随朝向翻转而反向看歪。
        let (gx, gy) = if p.flip && p.hind_antenna <= 0.15 {
            (-p.gaze_x, p.gaze_y)
        } else {
            (p.gaze_x, p.gaze_y)
        };
        let gaze_screen_x = if p.flip && p.hind_antenna > 0.15 {
            -p.gaze_x
        } else {
            p.gaze_x
        };
        let facing_scale = if p.flip { -1.0 } else { 1.0 };

        let (
            mut pelvis,
            mut chest,
            mut neck,
            mut head,
            mut belly_drop,
            mut back_arch,
            sit_b,
            lie_b,
        ) = match p.mode {
            // 站姿四肢基准长度温和增加 ~11%（抬高骨盆/腹部并微抬胸颈），保持躯干饱满与 192×192 零裁切。
            BodyMode::Stand => (
                [64.0, 104.0],
                [110.0, 100.5],
                [118.0, 89.5],
                [HEAD_CENTER.0, HEAD_CENTER.1 - 1.0],
                129.5,
                74.5,
                0.0,
                0.0,
            ),
            BodyMode::Sit => (
                [94.0, 134.0],
                [122.0, 104.0],
                [118.0, 84.5],
                [HEAD_CENTER_SIT.0, HEAD_CENTER_SIT.1],
                150.0,
                79.0,
                1.0,
                0.0,
            ),
            BodyMode::Lie => (
                [64.0, 134.0],
                [126.0, 122.0],
                [128.0, 106.0],
                [HEAD_CENTER_LIE.0, HEAD_CENTER_LIE.1],
                150.0,
                99.0,
                0.0,
                1.0,
            ),
        };

        // 脊柱动态拉伸（~1.45×）与体积守恒（拉长收细、压实变宽），叠加脖颈前伸。
        if p.spine_stretch.abs() > 1e-4 {
            let spine_len = (1.0 + 0.45 * p.spine_stretch).max(0.65);
            let vol_y = 1.0 / spine_len.sqrt();
            let span_x = f32::max(chest[0] - pelvis[0], 28.0);
            let delta_x = span_x * 0.45 * p.spine_stretch;
            pelvis[0] -= delta_x * 0.56;
            chest[0] += delta_x * 0.44;
            neck[0] += delta_x * 0.44;
            head[0] += delta_x * 0.44;
            let mid_y = (back_arch + belly_drop) * 0.5;
            let half_h = (belly_drop - back_arch) * 0.5 * vol_y;
            back_arch = mid_y - half_h;
            belly_drop = (mid_y + half_h).min(GROUND);
        }
        if p.neck_stretch > 1e-4 {
            neck[0] += 3.0 * p.neck_stretch;
            neck[1] -= 2.2 * p.neck_stretch;
            head[0] += 6.5 * p.neck_stretch;
            head[1] -= 5.0 * p.neck_stretch;
        }

        // 脊柱弓背（>0）与塌腰压低前胸（<0，用于伸懒腰/蓄力扑）
        let arch = p.spine_arch;
        if arch < 0.0 {
            let a = -arch;
            chest[1] += 13.0 * a;
            chest[0] += 5.0 * a;
            neck[1] += 11.0 * a;
            head[1] += 10.0 * a;
            pelvis[1] -= 5.0 * a;
            back_arch += 5.0 * a;
            belly_drop += 5.0 * a;
        } else if arch > 0.0 {
            let high_arch = if sit_b == 0.0 && lie_b == 0.0 && p.dangle <= 0.1 {
                ((arch - 0.35) / 0.65).clamp(0.0, 1.0)
            } else {
                0.0
            };
            back_arch -= 16.0 * arch + 10.0 * high_arch;
            belly_drop -= 7.0 * arch + 14.0 * high_arch;
            pelvis[0] += 5.0 * arch + 4.0 * high_arch;
            chest[0] -= 4.0 * arch + 3.0 * high_arch;
            pelvis[1] -= 4.0 * arch + 4.0 * high_arch;
            chest[1] -= 3.0 * arch + 4.0 * high_arch;
        }

        // 被拎起悬空的布娃娃垂坠：重力拉长下半身、胸颈微提
        let d = p.dangle;
        if d > 0.0 {
            pelvis[0] += 10.0 * d;
            pelvis[1] += 16.0 * d;
            chest[0] -= 4.0 * d;
            chest[1] -= 5.0 * d;
            neck[1] -= 6.0 * d;
            head[1] -= 7.0 * d;
            belly_drop += 12.0 * d;
            back_arch -= 4.0 * d;
        }

        // 舔毛低头凑近竖起的后腿大腿根部
        let dip = p.head_dip;
        let mut head_tilt = p.head_tilt + gx * 5.0;
        if dip > 0.0 {
            head[0] -= 20.0 * dip;
            head[1] += 20.0 * dip;
            neck[0] -= 10.0 * dip;
            neck[1] += 9.0 * dip;
            head_tilt -= 26.0 * dip;
        }

        // 整体身体位移与压扁
        let squash_pt = |pt: [f32; 2]| -> [f32; 2] {
            let x = BODY_PIVOT.0 + (pt[0] - BODY_PIVOT.0) / p.body_squash.sqrt() + p.body_dx;
            let y = BODY_PIVOT.1 + (pt[1] - BODY_PIVOT.1) * p.body_squash + p.body_dy;
            [x, y]
        };
        pelvis = squash_pt(pelvis);
        chest = squash_pt(chest);
        neck = [
            neck[0] + p.body_dx,
            BODY_PIVOT.1 + (neck[1] - BODY_PIVOT.1) * p.body_squash + p.body_dy * 0.75,
        ];

        // 躯干俯仰角（奔跑前倾、扑跃抬头、刹车后仰）
        let tilt = p.body_tilt;
        if tilt.abs() > 0.01 {
            let pivot = (
                TORSO_TILT_PIVOT.0 + p.body_dx,
                TORSO_TILT_PIVOT.1 + p.body_dy,
            );
            pelvis = rotate_pt(pelvis, pivot, tilt);
            chest = rotate_pt(chest, pivot, tilt);
            neck = rotate_pt(neck, pivot, tilt);
            head = rotate_pt(head, pivot, tilt * 0.65);
            head_tilt += tilt * 0.35;
        }

        // 头部在脖子之上叠加偏移与视线微动
        let (hx, hy) = p.mode.head_center();
        let neck_rot = (
            NECK_PIVOT.0 + hx - HEAD_CENTER.0 + p.body_dx,
            NECK_PIVOT.1 + hy - HEAD_CENTER.1 + p.body_dy * 0.6,
        );
        let head_base = [
            head[0] + p.body_dx + p.head_dx + gx * 1.6,
            head[1] + p.body_dy * 0.6 + p.head_dy + gy * 1.2,
        ];
        head = rotate_pt(head_base, neck_rot, head_tilt);

        // 四条腿骨骼：0=前近, 1=前远, 2=后近, 3=后远（带 2-Bone IK）
        let legs = build_legs(&p, squash_pt);

        // 尾巴四节点
        let tail = build_tail(&p, squash_pt);

        // 高拉长「窜（Dart）」区间：双耳气动紧贴脑后。
        let dart = dart_intensity_of(p.spine_stretch, p.limb_stretch);
        let ear_l = p.ear_l + (-32.0 - p.ear_l) * dart;
        let ear_r = p.ear_r + (-24.0 - p.ear_r) * dart;

        Self {
            pelvis,
            chest,
            neck,
            head,
            head_tilt,
            body_squash: p.body_squash,
            torso_belly_drop: BODY_PIVOT.1
                + (belly_drop - BODY_PIVOT.1) * p.body_squash
                + p.body_dy,
            torso_back_arch: BODY_PIVOT.1 + (back_arch - BODY_PIVOT.1) * p.body_squash + p.body_dy,
            spine_stretch: p.spine_stretch,
            limb_stretch: p.limb_stretch,
            neck_stretch: p.neck_stretch,
            sit_blend: sit_b * (1.0 - d),
            lie_blend: lie_b * (1.0 - d),
            dangle: d,
            legs,
            tail,
            ear_l,
            ear_r,
            eye_open: p.eye_open,
            eye_l: p.eye_l,
            eye_r: p.eye_r,
            brow_press: p.brow_press,
            brow_tilt: p.brow_tilt,
            lower_lid: p.lower_lid,
            gaze_x: gx,
            gaze_y: gy,
            gaze_screen_x,
            blush: p.blush,
            pupil_scale: p.pupil_scale,
            tongue_out: p.tongue_out,
            mouth_open: p.mouth_open,
            lick_phase: p.lick_phase,
            fur_puff: p.fur_puff,
            cover_eyes: p.cover_eyes,
            cover_peek: p.cover_peek,
            face_groom: p.face_groom,
            hind_antenna: p.hind_antenna,
            ground_alpha: p.ground_alpha,
            landing_dust: p.landing_dust,
            panic_run: p.panic_run,
            dizzy: p.dizzy,
            dizzy_phase: p.dizzy_phase,
            facing_scale,
            head_yaw: facing_scale,
            tail_yaw: facing_scale,
            emotion: p.emotion,
            collar: p.collar,
            flip: p.flip,
            prop: p.prop,
            stage_prop: crate::stage_prop::StageProp::from_prop(p.prop),
            landing_surface: p.landing_surface,
            physique: Physique::IDENTITY,
        }
    }
}

pub(crate) fn dart_intensity_of(spine_stretch: f32, limb_stretch: f32) -> f32 {
    let combined = spine_stretch.max(0.0) * 0.6 + limb_stretch.max(0.0) * 0.4;
    ((combined - 0.35) / 0.65).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests;
