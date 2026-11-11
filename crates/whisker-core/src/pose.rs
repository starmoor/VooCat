//! Pose：猫的全部可动参数。动画就是随时间改这些数，画法只读它们。
//! 子模块导航：高频动作第二姿态变体 `variants`。

mod variants;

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

impl Pose {
    /// 把越界参数收回合法范围，动画与 mod 给的数都先过这一关。
    pub fn sanitized(mut self) -> Pose {
        // 非有限数会把整条路径变成画不出来，先逐个字段换回默认值，再做范围收拢。
        let fallback = Pose::default();
        let fix = |v: f32, d: f32| if v.is_finite() { v } else { d };
        let fix4 = |a: [f32; 4], d: [f32; 4]| std::array::from_fn(|i| fix(a[i], d[i]));
        let fix2 = |a: [f32; 2], d: [f32; 2]| std::array::from_fn(|i| fix(a[i], d[i]));
        self.body_dx = fix(self.body_dx, fallback.body_dx);
        self.body_dy = fix(self.body_dy, fallback.body_dy);
        self.body_squash = fix(self.body_squash, fallback.body_squash);
        self.head_dx = fix(self.head_dx, fallback.head_dx);
        self.head_dy = fix(self.head_dy, fallback.head_dy);
        self.head_tilt = fix(self.head_tilt, fallback.head_tilt);
        self.ear_l = fix(self.ear_l, fallback.ear_l);
        self.ear_r = fix(self.ear_r, fallback.ear_r);
        self.eye_open = fix(self.eye_open, fallback.eye_open);
        self.eye_l = fix(self.eye_l, fallback.eye_l);
        self.eye_r = fix(self.eye_r, fallback.eye_r);
        self.brow_press = fix(self.brow_press, fallback.brow_press);
        self.brow_tilt = fix(self.brow_tilt, fallback.brow_tilt);
        self.lower_lid = fix(self.lower_lid, fallback.lower_lid);
        self.gaze_x = fix(self.gaze_x, fallback.gaze_x);
        self.gaze_y = fix(self.gaze_y, fallback.gaze_y);
        self.blush = fix(self.blush, fallback.blush);
        self.leg_dx = fix4(self.leg_dx, fallback.leg_dx);
        self.leg_lift = fix4(self.leg_lift, fallback.leg_lift);
        self.tail_lift = fix(self.tail_lift, fallback.tail_lift);
        self.tail_wag = fix(self.tail_wag, fallback.tail_wag);
        self.paw_lift = fix2(self.paw_lift, fallback.paw_lift);
        self.cover_eyes = fix(self.cover_eyes, fallback.cover_eyes);
        self.cover_peek = fix(self.cover_peek, fallback.cover_peek);
        self.face_groom = fix(self.face_groom, fallback.face_groom);
        self.hind_antenna = fix(self.hind_antenna, fallback.hind_antenna);
        self.head_dip = fix(self.head_dip, fallback.head_dip);
        self.tongue_out = fix(self.tongue_out, fallback.tongue_out);
        self.mouth_open = fix(self.mouth_open, fallback.mouth_open);
        self.lick_phase = fix(self.lick_phase, fallback.lick_phase);
        self.paw_spread = fix(self.paw_spread, fallback.paw_spread);
        self.pupil_scale = fix(self.pupil_scale, fallback.pupil_scale);
        self.fur_puff = fix(self.fur_puff, fallback.fur_puff);
        self.spine_arch = fix(self.spine_arch, fallback.spine_arch);
        self.spine_stretch = fix(self.spine_stretch, fallback.spine_stretch);
        self.limb_stretch = fix(self.limb_stretch, fallback.limb_stretch);
        self.neck_stretch = fix(self.neck_stretch, fallback.neck_stretch);
        self.body_tilt = fix(self.body_tilt, fallback.body_tilt);
        self.dangle = fix(self.dangle, fallback.dangle);
        self.ground_alpha = fix(self.ground_alpha, fallback.ground_alpha);
        self.landing_dust = fix(self.landing_dust, fallback.landing_dust);
        self.panic_run = fix(self.panic_run, fallback.panic_run);
        self.dizzy = fix(self.dizzy, fallback.dizzy);
        self.dizzy_phase = fix(self.dizzy_phase, fallback.dizzy_phase);

        let clamp = |v: f32, lo: f32, hi: f32| v.clamp(lo, hi);
        let wrap_phase = |v: f32| {
            let tau = std::f32::consts::TAU;
            if v.abs() >= tau { v % tau } else { v }
        };
        self.body_dx = clamp(self.body_dx, -256.0, 256.0);
        self.body_dy = clamp(self.body_dy, -256.0, 256.0);
        self.body_squash = clamp(self.body_squash, 0.5, 1.5);
        self.head_dx = clamp(self.head_dx, -128.0, 128.0);
        self.head_dy = clamp(self.head_dy, -128.0, 128.0);
        self.head_tilt = clamp(self.head_tilt, -90.0, 90.0);
        self.ear_l = clamp(self.ear_l, -90.0, 90.0);
        self.ear_r = clamp(self.ear_r, -90.0, 90.0);
        self.eye_open = clamp(self.eye_open, 0.0, 1.0);
        self.eye_l = clamp(self.eye_l, 0.0, 1.0);
        self.eye_r = clamp(self.eye_r, 0.0, 1.0);
        self.brow_press = clamp(self.brow_press, -1.0, 1.0);
        self.brow_tilt = clamp(self.brow_tilt, -1.0, 1.0);
        self.lower_lid = clamp(self.lower_lid, 0.0, 1.0);
        self.gaze_x = clamp(self.gaze_x, -1.0, 1.0);
        self.gaze_y = clamp(self.gaze_y, -1.0, 1.0);
        self.blush = clamp(self.blush, 0.0, 1.0);
        self.leg_dx = self.leg_dx.map(|v| clamp(v, -128.0, 128.0));
        self.leg_lift = self.leg_lift.map(|v| clamp(v, -128.0, 128.0));
        self.tail_lift = clamp(self.tail_lift, -120.0, 120.0);
        self.tail_wag = clamp(self.tail_wag, -120.0, 120.0);
        self.paw_lift = self.paw_lift.map(|v| clamp(v, -128.0, 128.0));
        self.cover_eyes = clamp(self.cover_eyes, 0.0, 1.0);
        self.cover_peek = clamp(self.cover_peek, 0.0, 1.0);
        self.face_groom = clamp(self.face_groom, 0.0, 1.0);
        self.hind_antenna = clamp(self.hind_antenna, 0.0, 1.0);
        self.head_dip = clamp(self.head_dip, 0.0, 1.0);
        self.tongue_out = clamp(self.tongue_out, 0.0, 1.0);
        self.mouth_open = clamp(self.mouth_open, 0.0, 1.0);
        self.lick_phase = wrap_phase(self.lick_phase);
        self.paw_spread = clamp(self.paw_spread, 0.0, 1.0);
        self.pupil_scale = clamp(self.pupil_scale, 0.28, 1.4);
        self.fur_puff = clamp(self.fur_puff, 0.0, 1.0);
        self.spine_arch = clamp(self.spine_arch, -1.0, 1.0);
        self.spine_stretch = clamp(self.spine_stretch, -0.35, 1.0);
        self.limb_stretch = clamp(self.limb_stretch, 0.0, 1.0);
        self.neck_stretch = clamp(self.neck_stretch, 0.0, 1.0);
        self.body_tilt = clamp(self.body_tilt, -35.0, 35.0);
        self.dangle = clamp(self.dangle, 0.0, 1.0);
        self.ground_alpha = clamp(self.ground_alpha, 0.0, 1.0);
        self.landing_dust = clamp(self.landing_dust, 0.0, 1.0);
        self.panic_run = clamp(self.panic_run, 0.0, 1.0);
        self.dizzy = clamp(self.dizzy, 0.0, 1.0);
        self.dizzy_phase = wrap_phase(self.dizzy_phase);
        self
    }
}

/// 真实猫咪竖腿舔毛节律生成器：
/// 每一舔分为“低头凑近大腿 -> 伸舌向上顺毛拉起 -> 收舌回位微停”三段，
/// `with_pause` 开启时每舔 3 下停顿半拍（眼神仍锁定大腿），避免呆板定格或舌头一直耷拉。
/// 返回 `(head_dip, head_dx, head_dy, head_tilt, tongue_out, lick_phase, leg_push, eye_open)`。
pub(crate) fn groom_lick_cycle(
    sec: f32,
    stroke_secs: f32,
    phase_offset: f32,
    with_pause: bool,
) -> (f32, f32, f32, f32, f32, f32, f32, f32) {
    let smooth = |t: f32| {
        let x = t.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;

    let t_total = sec + phase_offset * stroke_secs;
    let u = if with_pause {
        let bout = stroke_secs * 3.65;
        let in_bout = t_total.rem_euclid(bout);
        if in_bout >= stroke_secs * 3.0 {
            let p = ((in_bout - stroke_secs * 3.0) / (stroke_secs * 0.65)).clamp(0.0, 1.0);
            let breathe = (p * std::f32::consts::PI).sin();
            return (
                0.78 - 0.02 * breathe,
                0.0,
                -1.5 - 0.8 * breathe,
                2.5 + 1.5 * breathe,
                0.0,
                0.0,
                0.0,
                0.66,
            );
        }
        (in_bout / stroke_secs).fract()
    } else {
        (t_total / stroke_secs).fract()
    };

    if u < 0.24 {
        let s = smooth(u / 0.24);
        let tongue = smooth((u - 0.08) / 0.16) * 0.95;
        (
            lerp(0.78, 0.98, s),
            lerp(0.0, -5.5, s),
            lerp(-1.5, 5.0, s),
            lerp(2.5, -9.0, s),
            tongue,
            lerp(-1.2, -0.6, s),
            s * 0.35,
            lerp(0.64, 0.14, s),
        )
    } else if u < 0.62 {
        let t = (u - 0.24) / 0.38;
        let s = smooth(t);
        let tongue = if t < 0.62 {
            0.95
        } else {
            lerp(0.95, 0.0, smooth((t - 0.62) / 0.38))
        };
        (
            lerp(0.98, 0.72, s),
            lerp(-5.5, 1.5, s),
            lerp(5.0, -4.5, s),
            lerp(-9.0, 6.0, s),
            tongue,
            lerp(-0.6, 1.4, s),
            0.35 + 0.65 * (t * std::f32::consts::PI).sin(),
            lerp(0.14, 0.48, s),
        )
    } else {
        let s = smooth((u - 0.62) / 0.38);
        (
            lerp(0.72, 0.78, s),
            lerp(1.5, 0.0, s),
            lerp(-4.5, -1.5, s),
            lerp(6.0, 2.5, s),
            0.0,
            0.0,
            (1.0 - s) * 0.2,
            lerp(0.48, 0.64, s),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_replaces_non_finite_with_defaults() {
        let p = Pose {
            body_dx: f32::NAN,
            gaze_y: f32::INFINITY,
            leg_dx: [1.0, f32::NAN, 2.0, f32::NEG_INFINITY],
            paw_lift: [f32::NAN, 3.0],
            head_tilt: 12.0,
            hind_antenna: f32::NAN,
            pupil_scale: f32::INFINITY,
            ..Pose::default()
        }
        .sanitized();
        assert_eq!(p.body_dx, 0.0);
        assert_eq!(p.gaze_y, 0.0);
        assert_eq!(p.leg_dx, [1.0, 0.0, 2.0, 0.0]);
        assert_eq!(p.paw_lift, [0.0, 3.0]);
        assert_eq!(p.head_tilt, 12.0, "正常的值不动");
        assert_eq!(p.hind_antenna, 0.0);
        assert_eq!(p.pupil_scale, 1.0);
    }

    #[test]
    fn sanitize_clamps() {
        let p = Pose {
            eye_open: 7.0,
            gaze_x: -3.0,
            hind_antenna: 2.0,
            pupil_scale: 9.0,
            ..Pose::default()
        }
        .sanitized();
        assert_eq!(p.eye_open, 1.0);
        assert_eq!(p.gaze_x, -1.0);
        assert_eq!(p.hind_antenna, 1.0);
        assert_eq!(p.pupil_scale, 1.4);
    }

    #[test]
    fn default_is_neutral() {
        let p = Pose::default();
        assert_eq!(p.body_squash, 1.0);
        assert_eq!(p.pupil_scale, 1.0);
        assert!(!p.flip);
    }

    #[test]
    fn sanitize_clamps_all_kinematic_and_phase_fields() {
        let tau = std::f32::consts::TAU;
        let hi = Pose {
            body_dx: 1e5,
            body_dy: -1e5,
            head_dx: 999.0,
            head_dy: -999.0,
            head_tilt: 500.0,
            ear_l: 300.0,
            ear_r: -300.0,
            leg_dx: [500.0, -500.0, f32::NAN, f32::INFINITY],
            leg_lift: [500.0, -500.0, f32::NEG_INFINITY, 10.0],
            tail_lift: 400.0,
            tail_wag: -400.0,
            paw_lift: [999.0, -999.0],
            lick_phase: 100.0,
            dizzy_phase: -100.0,
            ..Pose::default()
        }
        .sanitized();
        assert_eq!((hi.body_dx, hi.body_dy), (256.0, -256.0));
        assert_eq!((hi.head_dx, hi.head_dy), (128.0, -128.0));
        assert_eq!((hi.head_tilt, hi.ear_l, hi.ear_r), (90.0, 90.0, -90.0));
        assert_eq!(hi.leg_dx, [128.0, -128.0, 0.0, 0.0]);
        assert_eq!(hi.leg_lift, [128.0, -128.0, 0.0, 10.0]);
        assert_eq!((hi.tail_lift, hi.tail_wag), (120.0, -120.0));
        assert_eq!(hi.paw_lift, [128.0, -128.0]);
        assert!(hi.lick_phase.is_finite() && hi.lick_phase > 0.0 && hi.lick_phase < tau);
        assert!(hi.dizzy_phase.is_finite() && hi.dizzy_phase < 0.0 && hi.dizzy_phase > -tau);

        // 非有限相位归零，合法退场位移与全部变体采样零偏移。
        let nan_phase = Pose {
            lick_phase: f32::NAN,
            dizzy_phase: f32::NEG_INFINITY,
            body_dx: 172.0,
            ..Pose::default()
        }
        .sanitized();
        assert_eq!((nan_phase.lick_phase, nan_phase.dizzy_phase), (0.0, 0.0));
        assert_eq!(nan_phase.body_dx, 172.0);
        for variant in PoseVariant::ALL {
            let span = variant.default_span_secs();
            for step in 0..=8 {
                let p = sample_pose_variant(variant, span * step as f32 / 8.0);
                assert_eq!(p.sanitized(), p, "{variant:?} step={step} 不应发生偏移");
            }
        }
    }

    #[test]
    fn sanitize_clamps_stretch_fields() {
        let p = Pose {
            spine_stretch: 3.0,
            limb_stretch: -2.0,
            neck_stretch: f32::NAN,
            ..Pose::default()
        }
        .sanitized();
        assert_eq!(p.spine_stretch, 1.0);
        assert_eq!(p.limb_stretch, 0.0);
        assert_eq!(p.neck_stretch, 0.0);

        let compressed = Pose {
            spine_stretch: -1.5,
            limb_stretch: 2.5,
            neck_stretch: 2.5,
            ..Pose::default()
        }
        .sanitized();
        assert_eq!(compressed.spine_stretch, -0.35);
        assert_eq!(compressed.limb_stretch, 1.0);
        assert_eq!(compressed.neck_stretch, 1.0);
    }
}
