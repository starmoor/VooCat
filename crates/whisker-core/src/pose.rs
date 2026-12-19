//! Pose：猫的全部可动参数。动画就是随时间改这些数，画法只读它们。
//! 子模块导航：有限值净化与竖腿舔毛节律 `sanitize`；高频动作第二姿态变体 `variants`；单元测试 `tests`。

mod sanitize;
mod variants;

pub(crate) use sanitize::groom_lick_cycle;
pub use variants::{PoseVariant, STRETCH_BOW_MS, YAWN_BIG_MS, sample_pose_variant};

/// 整个窗口的逻辑画布：上面 96 给气泡，下面 192 是猫。
pub const SCENE_SIZE: (f32, f32) = (192.0, 288.0);
/// 猫那块 192×192 区域的上沿在窗口里的纵向偏移。
pub const CAT_TOP: f32 = 96.0;
/// 站姿下头部中心在猫的那块区域里的位置。
pub const HEAD_CENTER: (f32, f32) = (129.0, 69.0);
/// 坐姿下头部中心在猫的那块区域里的位置。
pub const HEAD_CENTER_SIT: (f32, f32) = (126.0, 63.5);
/// 趴着时头部中心在猫的那块区域里的位置。
pub const HEAD_CENTER_LIE: (f32, f32) = (138.0, 88.0);

/// 身体的大形态。站着、坐着、趴着三种，腿和身体的画法不同。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BodyMode {
    #[default]
    Stand,
    Sit,
    /// 趴着，睡觉或趴窝时用。
    Lie,
}

impl BodyMode {
    /// 这个形态下头部中心在猫的那块 192×192 区域里的位置。渲染与内核共用，视线才对得上画出来的头。
    pub fn head_center(self) -> (f32, f32) {
        match self {
            BodyMode::Stand => HEAD_CENTER,
            BodyMode::Sit => HEAD_CENTER_SIT,
            BodyMode::Lie => HEAD_CENTER_LIE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub mode: BodyMode,
    /// 身体整体的偏移，逻辑像素。
    pub body_dx: f32,
    pub body_dy: f32,
    /// 身体纵向缩放，小于 1 是压扁，大于 1 是拉长。
    pub body_squash: f32,
    /// 头相对身体的偏移与倾斜，倾斜单位是度，正值向右歪。
    pub head_dx: f32,
    pub head_dy: f32,
    pub head_tilt: f32,
    /// 两只耳朵各自附加的旋转角度，单位是度（正值顺时针，勿传弧度）。
    pub ear_l: f32,
    pub ear_r: f32,
    /// 眼睛睁开程度，再分别乘以左右眼的系数，用来眨单眼。
    pub eye_open: f32,
    pub eye_l: f32,
    pub eye_r: f32,
    /// 眉骨/上眼睑压迫程度（-1.0 好奇挑眉抬起上缘，0.0 中性，+1.0 压眉/上眼睑下压）。
    pub brow_press: f32,
    /// 眉眼倾斜角度（-1.0 委屈外垂八字眉，0.0 中性，+1.0 警觉/不满内压倒八眉）。
    pub brow_tilt: f32,
    /// 下眼睑上推程度（0.0 中性，1.0 开心眯眼笑或半睁不耐烦）。
    pub lower_lid: f32,
    /// 视线方向，各分量取 -1 到 1，决定瞳孔偏移与头的微动。
    pub gaze_x: f32,
    pub gaze_y: f32,
    /// 腮红浓度，0 到 1。
    pub blush: f32,
    /// 四条腿的前后位移与抬脚高度：前近、前远、后近、后远，逻辑像素。
    pub leg_dx: [f32; 4],
    pub leg_lift: [f32; 4],
    /// 尾根抬起的旋转角度，单位是度，正值尾巴上扬。
    pub tail_lift: f32,
    /// 尾尖左右摆动的相位偏移，单位是度。
    pub tail_wag: f32,
    /// 朝左。默认朝右。
    pub flip: bool,
    /// 两只前爪各抬起多少，逻辑像素。坐着敲键盘时用。
    pub paw_lift: [f32; 2],
    /// 双前爪抬起捂眼的程度，0 是正常，1 是完全捂住眼睛。
    pub cover_eyes: f32,
    /// 捂眼后从爪缝里偷瞄的程度，0 是严严实实捂住，1 是挪开一条缝偷看。
    pub cover_peek: f32,
    /// 近侧前爪抬至嘴边舔拭并抹脸的程度，0 是正常，1 是完全进入抹脸舔爪。
    pub face_groom: f32,
    /// 近侧后腿高举成“天线”的程度，0 是正常，1 是竖直高举（舔毛连接猫星）。
    pub hind_antenna: f32,
    /// 舔毛时低头凑向后腿的程度，0 是正常抬头，1 是低头舔舐。
    pub head_dip: f32,
    /// 粉色小舌头伸出的程度，0 是收起，1 是伸出舔毛。
    pub tongue_out: f32,
    /// 嘴巴张开程度（0 为闭合/微笑，1 为大张，供打哈欠及后续进食/喵叫/轻惊共用）。
    pub mouth_open: f32,
    /// 舔毛舌头往复动作的相位（弧度）。
    pub lick_phase: f32,
    /// 脚趾张开露肉垫的程度，0 是收拢，1 是开花张开。
    pub paw_spread: f32,
    /// 瞳孔缩放倍率（1.0 正常，0.5 缩成竖线，1.3 兴奋放大）。
    pub pupil_scale: f32,
    /// 毛发蓬松程度（0 正常，1 炸毛/蓬松）。
    pub fur_puff: f32,
    /// 脊柱弓背/塌腰程度（-1.0 塌腰压低胸口蓄力/伸懒腰，+1.0 弓背耸肩）。
    pub spine_arch: f32,
    /// 脊柱动态拉伸（0.0 正常，1.0 拉长至 ~1.45× 并体积守恒收细，负值 -0.35..0.0 蓄力压实变宽）。
    pub spine_stretch: f32,
    /// 四肢动态伸长（0.0 正常，1.0 伸长至 ~1.40×，用于扑跃腾空、窜逃、伸懒腰、高跳够窗）。
    pub limb_stretch: f32,
    /// 脖颈动态拉长（0.0 正常，1.0 前伸拉长，用于窜出、探头、惊吓瞬间）。
    pub neck_stretch: f32,
    /// 躯干俯仰角，单位度（正值前倾，负值后仰）。
    pub body_tilt: f32,
    /// 被拎起悬空的布娃娃放松程度（0 正常受力，1 完全悬空垂腿）。
    pub dangle: f32,
    /// 临时地面显示透明度（0 平时隐藏，1 落地/奔跑瞬间显现并渐隐）。
    pub ground_alpha: f32,
    /// 落地扬尘特效强度（0 无，1 最浓）。
    pub landing_dust: f32,
    /// 落地特效对应的表面材质（地面显示土台与扬尘，窗顶仅显示轻盈接触线与微弧）。
    pub landing_surface: LandingSurface,
    /// 汤姆猫式惊恐狂奔残影与速度线强度（0 无，1 最强）。
    pub panic_run: f32,
    /// 晕眩反应强度（0 无，1 最强）。
    pub dizzy: f32,
    /// 晕眩星环与视线旋转相位（弧度，正负决定旋转方向）。
    pub dizzy_phase: f32,
    /// 情绪与面部表情状态。
    pub emotion: Emotion,
    /// 脖子上的装饰品/项圈（可扩展更换）。
    pub collar: Collar,
    /// 身边的小道具。
    pub prop: Prop,
}

/// 猫的情绪与表情状态：驱动眉眼、嘴巴形态、炸毛与情绪特效。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Emotion {
    #[default]
    Neutral,
    Happy,
    Curious,
    Sleepy,
    /// 惊恐炸毛：针尖瞳孔、惊呼张嘴、背毛尾巴炸刺与惊吓射线。
    Panic,
}

/// 脖子上的装饰品/项圈（未来可在换装系统中自由更换）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Collar {
    #[default]
    None,
    /// 红项圈 + 金色小鱼名牌（纯饰品模型，不渲染文字）。
    FishTag,
    /// 红项圈 + 金色小铃铛（预留款式）。
    Bell,
    /// 红色蝴蝶结领结（预留款式）。
    Bowtie,
}

/// 猫身边的小道具。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Prop {
    #[default]
    None,
    Keyboard,
    Nest,
    Blanket,
    FoodBowl,
    WaterBowl,
    YarnBall,
    ScratchPost,
    PeekBox,
    TreatFish,
    TreatTube,
}

/// 落地特效对应的支撑表面材质。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LandingSurface {
    #[default]
    Ground,
    Window,
}

impl Default for Pose {
    fn default() -> Self {
        Pose {
            mode: BodyMode::Stand,
            body_dx: 0.0,
            body_dy: 0.0,
            body_squash: 1.0,
            head_dx: 0.0,
            head_dy: 0.0,
            head_tilt: 0.0,
            ear_l: 0.0,
            ear_r: 0.0,
            eye_open: 1.0,
            eye_l: 1.0,
            eye_r: 1.0,
            brow_press: 0.0,
            brow_tilt: 0.0,
            lower_lid: 0.0,
            gaze_x: 0.0,
            gaze_y: 0.0,
            blush: 0.5,
            leg_dx: [0.0; 4],
            leg_lift: [0.0; 4],
            tail_lift: 0.0,
            tail_wag: 0.0,
            flip: false,
            paw_lift: [0.0; 2],
            cover_eyes: 0.0,
            cover_peek: 0.0,
            face_groom: 0.0,
            hind_antenna: 0.0,
            head_dip: 0.0,
            tongue_out: 0.0,
            mouth_open: 0.0,
            lick_phase: 0.0,
            paw_spread: 0.0,
            pupil_scale: 1.0,
            fur_puff: 0.0,
            spine_arch: 0.0,
            spine_stretch: 0.0,
            limb_stretch: 0.0,
            neck_stretch: 0.0,
            body_tilt: 0.0,
            dangle: 0.0,
            ground_alpha: 0.0,
            landing_dust: 0.0,
            landing_surface: LandingSurface::Ground,
            panic_run: 0.0,
            dizzy: 0.0,
            dizzy_phase: 0.0,
            emotion: Emotion::Neutral,
            collar: Collar::None,
            prop: Prop::None,
        }
    }
}

#[cfg(test)]
mod tests;
