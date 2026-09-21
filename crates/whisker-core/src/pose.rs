//! Pose：猫的全部可动参数。动画就是随时间改这些数，画法只读它们。

/// 整个窗口的逻辑画布：上面 96 给气泡，下面 192 是猫。
pub const SCENE_SIZE: (f32, f32) = (192.0, 288.0);
/// 猫那块 192×192 区域的上沿在窗口里的纵向偏移。
pub const CAT_TOP: f32 = 96.0;
/// 站姿下头部中心在猫的那块区域里的位置。
pub const HEAD_CENTER: (f32, f32) = (129.0, 69.0);
/// 坐姿下头部中心在猫的那块区域里的位置。
pub const HEAD_CENTER_SIT: (f32, f32) = (126.0, 58.0);
/// 趴着时头部中心在猫的那块区域里的位置。
pub const HEAD_CENTER_LIE: (f32, f32) = (142.0, 88.0);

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
    /// 两只耳朵各自附加的旋转角度。
    pub ear_l: f32,
    pub ear_r: f32,
    /// 眼睛睁开程度，再分别乘以左右眼的系数，用来眨单眼。
    pub eye_open: f32,
    pub eye_l: f32,
    pub eye_r: f32,
    /// 视线方向，各分量取 -1 到 1，决定瞳孔偏移与头的微动。
    pub gaze_x: f32,
    pub gaze_y: f32,
    /// 腮红浓度，0 到 1。
    pub blush: f32,
    /// 四条腿的前后位移与抬脚高度：前左、前右、后左、后右，逻辑像素。
    pub leg_dx: [f32; 4],
    pub leg_lift: [f32; 4],
    /// 尾根抬起的旋转角度，正值尾巴上扬。
    pub tail_lift: f32,
    /// 尾尖左右摆动的相位偏移，单位是度。
    pub tail_wag: f32,
    /// 朝左。默认朝右。
    pub flip: bool,
    /// 两只前爪各抬起多少，逻辑像素。坐着敲键盘时用。
    pub paw_lift: [f32; 2],
    /// 身边的小道具。
    pub prop: Prop,
}

/// 猫身边的小道具。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Prop {
    #[default]
    None,
    Keyboard,
    Nest,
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
            gaze_x: 0.0,
            gaze_y: 0.0,
            blush: 0.5,
            leg_dx: [0.0; 4],
            leg_lift: [0.0; 4],
            tail_lift: 0.0,
            tail_wag: 0.0,
            flip: false,
            paw_lift: [0.0; 2],
            prop: Prop::None,
        }
    }
}

impl Pose {
    /// 把越界参数收回合法范围，动画与 mod 给的数都先过这一关。
    pub fn sanitized(mut self) -> Pose {
        let clamp = |v: f32, lo: f32, hi: f32| v.clamp(lo, hi);
        self.body_squash = clamp(self.body_squash, 0.5, 1.5);
        self.eye_open = clamp(self.eye_open, 0.0, 1.0);
        self.eye_l = clamp(self.eye_l, 0.0, 1.0);
        self.eye_r = clamp(self.eye_r, 0.0, 1.0);
        self.gaze_x = clamp(self.gaze_x, -1.0, 1.0);
        self.gaze_y = clamp(self.gaze_y, -1.0, 1.0);
        self.blush = clamp(self.blush, 0.0, 1.0);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps() {
        let p = Pose {
            eye_open: 7.0,
            gaze_x: -3.0,
            ..Pose::default()
        }
        .sanitized();
        assert_eq!(p.eye_open, 1.0);
        assert_eq!(p.gaze_x, -1.0);
    }

    #[test]
    fn default_is_neutral() {
        let p = Pose::default();
        assert_eq!(p.body_squash, 1.0);
        assert!(!p.flip);
    }
}
