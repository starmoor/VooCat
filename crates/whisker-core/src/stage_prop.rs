//! 统一互动舞台道具契约：定义道具种类、三层渲染锚点、生命周期阶段与借用/打断退场状态机。

use std::f32::consts::TAU;

use crate::pose::{BodyMode, Collar, Emotion, Pose, Prop};

/// 舞台道具的渲染分层锚点（日常道具与开箱道具共用同一套三层约定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropLayer {
    /// 位于猫身、尾巴与远侧腿之后（如猫窝、门框内景、背后包裹）。
    BehindCat,
    /// 位于猫躯干之后、双前爪之前（如敲键盘小桌沿、踩奶软垫）。
    Mid,
    /// 位于猫身之前、气泡之下（如门扇与前门框、前景包裹、铭牌、星芒信号）。
    InFrontOfCat,
}

/// 日常及退场演出使用的舞台道具种类（保持 `Copy`，便于随 `RigPose` 传递）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropKind {
    /// 睡觉与开箱落户使用的软边猫窝。
    Nest,
    /// 敲键盘使用的倾斜透视小桌沿与 4 排机械键盘。
    DeskKeyboard,
    /// 独立踩奶使用的柔软格纹毛毯/软垫。
    Blanket,
    /// 吃饭互动使用的陶瓷猫粮饭碗。
    FoodBowl,
    /// 喝水互动使用的陶瓷水碗（带水面波纹）。
    WaterBowl,
    /// 玩耍互动使用的手绕毛线球。
    YarnBall,
    /// 挠抓互动使用的剑麻猫抓板立柱。
    ScratchPost,
    /// 退出演出使用的小木门。
    Door,
    /// 退出演出使用的暖绒猫窝主题。
    DepartBed,
    /// 退出演出使用的瓦楞纸箱主题。
    DepartBox,
}

impl PropKind {
    /// 是否为退出演出专属道具。
    pub const fn is_depart(self) -> bool {
        matches!(
            self,
            PropKind::Door | PropKind::DepartBed | PropKind::DepartBox
        )
    }

    /// 道具默认主渲染层。
    pub const fn primary_layer(self) -> PropLayer {
        match self {
            PropKind::Nest | PropKind::ScratchPost => PropLayer::BehindCat,
            PropKind::DeskKeyboard | PropKind::Blanket => PropLayer::Mid,
            PropKind::FoodBowl
            | PropKind::WaterBowl
            | PropKind::YarnBall
            | PropKind::Door
            | PropKind::DepartBed
            | PropKind::DepartBox => PropLayer::InFrontOfCat,
        }
    }

    /// 该道具是否需要在指定渲染层参与绘制（例如小木门/饭碗/水碗/毛线球/猫抓板同时横跨 `BehindCat` 与 `InFrontOfCat`）。
    pub const fn occupies(self, layer: PropLayer) -> bool {
        match self {
            PropKind::Nest => matches!(layer, PropLayer::BehindCat),
            PropKind::DeskKeyboard | PropKind::Blanket => matches!(layer, PropLayer::Mid),
            PropKind::FoodBowl
            | PropKind::WaterBowl
            | PropKind::YarnBall
            | PropKind::ScratchPost
            | PropKind::Door
            | PropKind::DepartBed
            | PropKind::DepartBox => {
                matches!(layer, PropLayer::BehindCat | PropLayer::InFrontOfCat)
            }
        }
    }

    /// 入场过渡时长（毫秒）。
    pub const fn enter_ms(self) -> f32 {
        match self {
            PropKind::Nest | PropKind::Blanket => 260.0,
            PropKind::ScratchPost => 250.0,
            PropKind::Door | PropKind::DepartBed | PropKind::DepartBox => 240.0,
            PropKind::DeskKeyboard | PropKind::FoodBowl | PropKind::WaterBowl => 220.0,
            PropKind::YarnBall => 200.0,
        }
    }

    /// 退场过渡时长（毫秒）。
    pub const fn exit_ms(self) -> f32 {
        match self {
            PropKind::Nest | PropKind::Blanket => 240.0,
            PropKind::Door | PropKind::DepartBed | PropKind::DepartBox | PropKind::ScratchPost => {
                220.0
            }
            PropKind::DeskKeyboard => 210.0,
            PropKind::FoodBowl | PropKind::WaterBowl => 200.0,
            PropKind::YarnBall => 190.0,
        }
    }

    /// 从 `Pose::prop` 声明转换。
    pub const fn from_prop(prop: Prop) -> Option<Self> {
        match prop {
            Prop::None => None,
            Prop::Nest => Some(PropKind::Nest),
            Prop::Keyboard => Some(PropKind::DeskKeyboard),
            Prop::Blanket => Some(PropKind::Blanket),
            Prop::FoodBowl => Some(PropKind::FoodBowl),
            Prop::WaterBowl => Some(PropKind::WaterBowl),
            Prop::YarnBall => Some(PropKind::YarnBall),
            Prop::ScratchPost => Some(PropKind::ScratchPost),
        }
    }
}

/// 道具统一生命周期阶段。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PropPhase {
    /// 正在入场，进度 `0.0..=1.0`。
    Entering(f32),
    /// 稳态激活中，携带行为驱动的连续参数（例如按键/按压相位、门扇开合度）。
    Active(f32),
    /// 正在退场，进度 `0.0..=1.0`（`0.0` 刚撤下，`1.0` 完全消失）。
    Exiting(f32),
}

impl PropPhase {
    /// 返回 `0.0..=1.0` 的可见/展开程度（入场从 0 到 1，激活恒为 1，退场从 1 到 0）。
    pub fn presence(self) -> f32 {
        match self {
            PropPhase::Entering(u) => finite_unit(u),
            PropPhase::Active(_) => 1.0,
            PropPhase::Exiting(u) => 1.0 - finite_unit(u),
        }
    }

    /// 返回激活态携带的驱动参数；入场或退场阶段返回 `0.0`。
    pub fn param(self) -> f32 {
        match self {
            PropPhase::Active(p) if p.is_finite() => p,
            _ => 0.0,
        }
    }

    /// 是否处于入场或退场过渡中（需要维持 60fps 渲染）。
    pub const fn is_transitioning(self) -> bool {
        matches!(self, PropPhase::Entering(_) | PropPhase::Exiting(_))
    }

    /// 收敛非法浮点值，防止渲染路径产生 NaN。
    pub fn sanitized(self) -> Self {
        match self {
            PropPhase::Entering(u) => PropPhase::Entering(finite_unit(u)),
            PropPhase::Active(p) => PropPhase::Active(if p.is_finite() { p } else { 0.0 }),
            PropPhase::Exiting(u) => PropPhase::Exiting(finite_unit(u)),
        }
    }
}

/// 单个正在舞台上呈现的道具实例。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageProp {
    pub kind: PropKind,
    pub phase: PropPhase,
}

impl StageProp {
    /// 构造处于 `Active` 稳态的道具。
    pub const fn active(kind: PropKind, param: f32) -> Self {
        Self {
            kind,
            phase: PropPhase::Active(param),
        }
    }

    /// 从 `Pose::prop` 构造稳态道具（供无状态 `RigPose::from_pose` 与静态渲染使用）。
    pub const fn from_prop(prop: Prop) -> Option<Self> {
        match PropKind::from_prop(prop) {
            Some(kind) => Some(Self::active(kind, 0.0)),
            None => None,
        }
    }

    /// 该道具是否处于过渡动画中。
    pub const fn is_transitioning(self) -> bool {
        self.phase.is_transitioning()
    }

    /// 收敛阶段浮点值。
    pub fn sanitized(self) -> Self {
        Self {
            kind: self.kind,
            phase: self.phase.sanitized(),
        }
    }
}

/// 超过该帧间隔（毫秒）视为跳帧或暂停恢复，道具直接贴合目标阶段不做拖影。
const PROP_SNAP_GAP_MS: f32 = 250.0;

/// 行为借用道具与打断自动退场的状态追踪器（由 `World` 每拍推进）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StagePropState {
    current: Option<StageProp>,
    pending: Option<(PropKind, f32)>,
}

impl StagePropState {
    /// 创建空道具状态。
    pub const fn new() -> Self {
        Self {
            current: None,
            pending: None,
        }
    }

    /// 当前需要渲染的道具快照。
    pub const fn current(&self) -> Option<StageProp> {
        self.current
    }

    /// 是否正在入场或退场过渡中。
    pub const fn is_animating(&self) -> bool {
        match self.current {
            Some(sp) => sp.phase.is_transitioning(),
            None => false,
        }
    }

    /// 立刻清空当前道具与排队目标（如进入或结束开箱时）。
    pub fn clear(&mut self) {
        self.current = None;
        self.pending = None;
    }

    /// 显式覆写当前道具阶段（如 `Depart` 演出直接控制小木门开合进度）。
    pub fn set_direct(&mut self, prop: StageProp) {
        self.current = Some(prop.sanitized());
        self.pending = None;
    }

    /// 打断当前借用：若道具正处于入场或激活态，立刻转入对应进度的退场阶段并清空排队项。
    pub fn interrupt(&mut self) {
        self.pending = None;
        if let Some(sp) = &mut self.current {
            match sp.phase {
                PropPhase::Entering(u) => {
                    sp.phase = PropPhase::Exiting((1.0 - finite_unit(u)).clamp(0.0, 1.0));
                }
                PropPhase::Active(_) => {
                    sp.phase = PropPhase::Exiting(0.0);
                }
                PropPhase::Exiting(_) => {}
            }
        }
    }

    /// 按当前目标道具声明 `(kind, param)` 与帧步长推进生命周期状态机。
    pub fn sync(&mut self, desired: Option<(PropKind, f32)>, dt_ms: f32) -> Option<StageProp> {
        let dt = if dt_ms.is_finite() && dt_ms > 0.0 {
            dt_ms
        } else {
            0.0
        };
        let desired = desired.map(|(k, p)| (k, if p.is_finite() { p } else { 0.0 }));

        if dt >= PROP_SNAP_GAP_MS {
            self.pending = None;
            self.current = desired.map(|(k, p)| StageProp::active(k, p));
            return self.current;
        }

        match (self.current, desired) {
            (None, None) => {
                self.pending = None;
            }
            (None, Some((kind, param))) => {
                self.pending = None;
                self.start_enter(kind, param, dt);
            }
            (Some(sp), None) => {
                self.pending = None;
                self.step_exit(sp, dt, 1.0);
            }
            (Some(sp), Some((want, param))) if sp.kind == want => {
                self.pending = None;
                self.step_same(sp, param, dt);
            }
            (Some(sp), Some((want, param))) => {
                // 切换道具时先将旧道具加速退场，再无缝展开新道具。
                self.pending = Some((want, param));
                self.step_exit(sp, dt, 1.8);
                if self.current.is_none()
                    && let Some((next_kind, next_param)) = self.pending.take()
                {
                    self.start_enter(next_kind, next_param, 0.0);
                }
            }
        }
        self.current
    }

    fn start_enter(&mut self, kind: PropKind, param: f32, dt: f32) {
        let u = dt / kind.enter_ms();
        let phase = if u >= 1.0 {
            PropPhase::Active(param)
        } else {
            PropPhase::Entering(u.clamp(0.0, 1.0))
        };
        self.current = Some(StageProp { kind, phase });
    }

    fn step_same(&mut self, sp: StageProp, param: f32, dt: f32) {
        let phase = match sp.phase {
            PropPhase::Entering(u) => {
                let next = finite_unit(u) + dt / sp.kind.enter_ms();
                if next >= 1.0 {
                    PropPhase::Active(param)
                } else {
                    PropPhase::Entering(next)
                }
            }
            PropPhase::Active(_) => PropPhase::Active(param),
            PropPhase::Exiting(u) => {
                let resumed = (1.0 - finite_unit(u)) + dt / sp.kind.enter_ms();
                if resumed >= 1.0 {
                    PropPhase::Active(param)
                } else {
                    PropPhase::Entering(resumed.clamp(0.0, 1.0))
                }
            }
        };
        self.current = Some(StageProp {
            kind: sp.kind,
            phase,
        });
    }

    fn step_exit(&mut self, sp: StageProp, dt: f32, speed: f32) {
        let base = match sp.phase {
            PropPhase::Entering(u) => 1.0 - finite_unit(u),
            PropPhase::Active(_) => 0.0,
            PropPhase::Exiting(u) => finite_unit(u),
        };
        let next = base + (dt * speed) / sp.kind.exit_ms();
        if next >= 1.0 {
            self.current = None;
        } else {
            self.current = Some(StageProp {
                kind: sp.kind,
                phase: PropPhase::Exiting(next.clamp(0.0, 1.0)),
            });
        }
    }
}

fn finite_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// 为 4 种互动扩展道具（饭碗、水碗、毛线球、猫抓板）采样真实猫写生姿态与道具驱动参数。
/// 返回 `(pose, prop_param)`；非这 4 种互动道具时返回默认站姿与 `0.0`。
pub fn sample_interactive_prop(kind: PropKind, t_sec: f32) -> (Pose, f32) {
    let t = if t_sec.is_finite() {
        t_sec.max(0.0)
    } else {
        0.0
    };
    let mut pose = Pose {
        collar: Collar::FishTag,
        ..Pose::default()
    };
    match kind {
        PropKind::FoodBowl => {
            let phase = (t * 2.2 * TAU).sin();
            let nibble = 0.5 + 0.5 * phase;
            let chew = (t * 4.4 * TAU).sin().max(0.0);
            pose.mode = BodyMode::Stand;
            pose.prop = Prop::FoodBowl;
            pose.emotion = Emotion::Happy;
            pose.body_dx = -10.0;
            pose.body_dy = 4.0 + 1.2 * nibble;
            pose.body_squash = 0.94 - 0.03 * nibble;
            pose.spine_arch = 0.14;
            pose.body_tilt = 12.0;
            pose.head_dx = -1.0;
            pose.head_dy = 14.0 + 3.2 * nibble;
            pose.head_tilt = 20.0 + 4.5 * nibble;
            pose.ear_l = -10.0 - 2.0 * nibble;
            pose.ear_r = -6.0;
            pose.eye_open = 0.35;
            pose.gaze_x = 0.35;
            pose.gaze_y = 0.85;
            pose.blush = 0.65;
            pose.mouth_open = 0.38 * chew;
            pose.tongue_out = 0.22 * chew;
            pose.tail_lift = 14.0;
            pose.tail_wag = (t * 1.4 * TAU).sin() * 14.0;
            (pose.sanitized(), nibble)
        }
        PropKind::WaterBowl => {
            let lap_wave = (t * 2.6 * TAU).sin();
            let lap = 0.5 + 0.5 * lap_wave;
            let ripple = (t * 1.3).fract();
            pose.mode = BodyMode::Stand;
            pose.prop = Prop::WaterBowl;
            pose.emotion = Emotion::Happy;
            pose.body_dx = -10.0;
            pose.body_dy = 5.0;
            pose.body_squash = 0.93;
            pose.spine_arch = 0.16;
            pose.body_tilt = 13.0;
            pose.head_dx = -1.0;
            pose.head_dy = 15.0 + 2.5 * lap;
            pose.head_tilt = 22.0 + 3.0 * lap;
            pose.ear_l = -8.0;
            pose.ear_r = -5.0;
            pose.eye_open = 0.42;
            pose.gaze_x = 0.30;
            pose.gaze_y = 0.88;
            pose.blush = 0.45;
            pose.tongue_out = 0.92 * lap;
            pose.lick_phase = lap_wave * 1.2;
            pose.mouth_open = 0.16 * lap;
            pose.tail_lift = 8.0;
            pose.tail_wag = (t * 1.1 * TAU).sin() * 9.0;
            (pose.sanitized(), ripple)
        }
        PropKind::YarnBall => {
            let roll = 0.5 + 0.5 * (t * 0.9 * TAU).sin();
            let bat = (t * 1.8 * TAU).sin().max(0.0);
            pose.mode = BodyMode::Sit;
            pose.prop = Prop::YarnBall;
            pose.emotion = Emotion::Curious;
            pose.body_dx = -8.0;
            pose.body_dy = 1.0;
            pose.body_tilt = 7.0 + 3.0 * bat;
            pose.spine_arch = -0.10;
            pose.head_dx = 2.0 + 3.0 * roll;
            pose.head_dy = 4.5;
            pose.head_tilt = -7.0 + 7.5 * roll;
            pose.ear_l = 8.0 * bat;
            pose.ear_r = -6.0 * (1.0 - bat);
            pose.eye_open = 1.0;
            pose.pupil_scale = 1.28;
            pose.gaze_x = 0.42 + 0.35 * roll;
            pose.gaze_y = 0.65;
            pose.leg_dx = [10.0 * bat, 2.0, 0.0, 0.0];
            pose.leg_lift = [9.0 * bat, 0.0, 0.0, 0.0];
            pose.paw_spread = 0.55 * bat;
            pose.tail_lift = 16.0;
            pose.tail_wag = (t * 1.8 * TAU).sin() * 22.0;
            (pose.sanitized(), roll)
        }
        PropKind::ScratchPost => {
            let cyc = t * 2.1 * TAU;
            let rake_a = 0.5 + 0.5 * cyc.sin();
            let rake_b = 0.5 + 0.5 * (cyc + std::f32::consts::PI).sin();
            pose.mode = BodyMode::Stand;
            pose.prop = Prop::ScratchPost;
            pose.emotion = Emotion::Happy;
            pose.body_dx = -6.0;
            pose.body_dy = 4.0;
            pose.body_squash = 1.0;
            pose.spine_arch = -0.22;
            pose.body_tilt = -8.0;
            pose.head_dx = 3.0;
            pose.head_dy = 3.0;
            pose.head_tilt = -7.0 + 4.0 * rake_a;
            pose.ear_l = 6.0;
            pose.ear_r = 6.0;
            pose.eye_open = 0.78;
            pose.gaze_x = 0.65;
            pose.gaze_y = -0.08;
            pose.leg_dx = [13.0 + 2.5 * rake_a, 10.5 + 2.5 * rake_b, -5.0, -4.0];
            pose.leg_lift = [14.0 + 9.0 * rake_a, 11.0 + 9.0 * rake_b, 0.0, 0.0];
            pose.paw_spread = 0.80;
            pose.tail_lift = 20.0;
            pose.tail_wag = (t * 1.3 * TAU).sin() * 12.0;
            (pose.sanitized(), rake_a)
        }
        _ => (pose, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enters_activates_and_exits_smoothly() {
        let mut st = StagePropState::new();
        assert_eq!(st.current(), None);

        let p1 = st.sync(Some((PropKind::DeskKeyboard, 0.4)), 110.0).unwrap();
        assert_eq!(p1.kind, PropKind::DeskKeyboard);
        assert!(matches!(p1.phase, PropPhase::Entering(u) if (u - 0.5).abs() < 0.01));
        assert!(st.is_animating());

        let p2 = st.sync(Some((PropKind::DeskKeyboard, 0.9)), 120.0).unwrap();
        assert_eq!(p2.phase, PropPhase::Active(0.9));
        assert!(!st.is_animating());

        let p3 = st.sync(None, 105.0).unwrap();
        assert!(matches!(p3.phase, PropPhase::Exiting(u) if (u - 0.5).abs() < 0.01));
        assert!(st.is_animating());

        assert_eq!(st.sync(None, 120.0), None);
        assert!(!st.is_animating());
    }

    #[test]
    fn interrupt_mid_enter_reverses_into_exit() {
        let mut st = StagePropState::new();
        let _ = st.sync(Some((PropKind::Nest, 0.0)), 65.0); // Entering(0.25)
        st.interrupt();
        let cur = st.current().unwrap();
        assert!(matches!(cur.phase, PropPhase::Exiting(u) if (u - 0.75).abs() < 0.01));
        assert_eq!(st.sync(None, 80.0), None);
    }

    #[test]
    fn reborrowing_during_exit_resumes_enter() {
        let mut st = StagePropState::new();
        let _ = st.sync(Some((PropKind::Blanket, 0.0)), 300.0); // snap to Active
        assert_eq!(st.current().unwrap().phase, PropPhase::Active(0.0));
        let _ = st.sync(None, 120.0); // Exiting(0.5)
        let resumed = st.sync(Some((PropKind::Blanket, 1.0)), 0.0).unwrap();
        assert!(matches!(resumed.phase, PropPhase::Entering(u) if (u - 0.5).abs() < 0.01));
    }

    #[test]
    fn switching_props_exits_old_then_enters_new() {
        let mut st = StagePropState::new();
        let _ = st.sync(Some((PropKind::DeskKeyboard, 0.0)), 300.0);
        let mid = st.sync(Some((PropKind::Nest, 0.0)), 60.0).unwrap();
        assert_eq!(mid.kind, PropKind::DeskKeyboard);
        assert!(matches!(mid.phase, PropPhase::Exiting(_)));

        let switched = st.sync(Some((PropKind::Nest, 0.0)), 100.0).unwrap();
        assert_eq!(switched.kind, PropKind::Nest);
        assert!(matches!(switched.phase, PropPhase::Entering(_)));
    }

    #[test]
    fn interactive_props_sample_valid_poses_and_lifecycle() {
        let kinds = [
            (PropKind::FoodBowl, Prop::FoodBowl),
            (PropKind::WaterBowl, Prop::WaterBowl),
            (PropKind::YarnBall, Prop::YarnBall),
            (PropKind::ScratchPost, Prop::ScratchPost),
        ];
        for (kind, prop) in kinds {
            assert_eq!(PropKind::from_prop(prop), Some(kind));
            assert!(kind.occupies(PropLayer::BehindCat));
            assert!(kind.occupies(PropLayer::InFrontOfCat));
            let (p0, param0) = sample_interactive_prop(kind, 0.1);
            let (p1, param1) = sample_interactive_prop(kind, 0.55);
            assert_eq!(p0.prop, prop);
            assert_eq!(p1.prop, prop);
            assert!(param0.is_finite() && param1.is_finite());
            assert_ne!(p0, p1, "{kind:?} 姿态应随时间变化");
        }
    }
}
