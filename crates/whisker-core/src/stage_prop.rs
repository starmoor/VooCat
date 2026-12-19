//! 统一互动舞台道具契约：定义道具种类、三层渲染锚点、生命周期阶段与借用/打断退场状态机。
//! 子模块导航：互动扩展道具写生姿态采样 `sample`、生命周期推进状态机 `state`。

mod sample;
mod state;
#[cfg(test)]
mod tests;

pub use sample::{sample_interactive_prop, sample_peek_box};
pub use state::StagePropState;

use crate::pose::Prop;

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
    /// 钻纸箱躲猫猫演出使用的瓦楞纸箱（支持箱内探耳、箱口探爪、惊喜蹦出三段）。
    PeekBox,
    /// 投喂小鱼干演出道具（落下的金黄小鱼干与小碟）。
    TreatFish,
    /// 投喂猫条演出道具（右侧递出的猫条包装与奶黄肉泥）。
    TreatTube,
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
            | PropKind::PeekBox
            | PropKind::TreatFish
            | PropKind::TreatTube
            | PropKind::Door
            | PropKind::DepartBed
            | PropKind::DepartBox => PropLayer::InFrontOfCat,
        }
    }

    /// 该道具是否需要在指定渲染层参与绘制（例如小木门/饭碗/水碗/毛线球/猫抓板/躲猫猫纸箱/零食投喂同时横跨 `BehindCat` 与 `InFrontOfCat`）。
    pub const fn occupies(self, layer: PropLayer) -> bool {
        match self {
            PropKind::Nest => matches!(layer, PropLayer::BehindCat),
            PropKind::DeskKeyboard | PropKind::Blanket => matches!(layer, PropLayer::Mid),
            PropKind::FoodBowl
            | PropKind::WaterBowl
            | PropKind::YarnBall
            | PropKind::ScratchPost
            | PropKind::PeekBox
            | PropKind::TreatFish
            | PropKind::TreatTube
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
            PropKind::ScratchPost | PropKind::PeekBox => 250.0,
            PropKind::Door | PropKind::DepartBed | PropKind::DepartBox => 240.0,
            PropKind::DeskKeyboard
            | PropKind::FoodBowl
            | PropKind::WaterBowl
            | PropKind::TreatFish
            | PropKind::TreatTube => 220.0,
            PropKind::YarnBall => 200.0,
        }
    }

    /// 退场过渡时长（毫秒）。
    pub const fn exit_ms(self) -> f32 {
        match self {
            PropKind::Nest | PropKind::Blanket => 240.0,
            PropKind::Door
            | PropKind::DepartBed
            | PropKind::DepartBox
            | PropKind::ScratchPost
            | PropKind::PeekBox => 220.0,
            PropKind::DeskKeyboard => 210.0,
            PropKind::FoodBowl
            | PropKind::WaterBowl
            | PropKind::TreatFish
            | PropKind::TreatTube => 200.0,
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
            Prop::PeekBox => Some(PropKind::PeekBox),
            Prop::TreatFish => Some(PropKind::TreatFish),
            Prop::TreatTube => Some(PropKind::TreatTube),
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

/// 「钻纸箱躲猫猫」三段互动演出态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PeekBoxStage {
    /// 躲在箱内探耳眨眼（`param ∈ [0.0, 1.0)`）。
    #[default]
    Hide,
    /// 鼠标靠近箱口探爪拍人（`param ∈ [1.0, 2.0)`）。
    Swat,
    /// 惊喜蹦出 + 纸箱弹性晃动（`param ∈ [2.0, 3.0]`）。
    Pop,
}

/// 将「钻纸箱躲猫猫」阶段与段内进度 `0.0..=1.0` 编码为 `PropPhase::Active(param)` 连续浮点参数。
pub fn encode_peek_box_param(stage: PeekBoxStage, progress: f32) -> f32 {
    let u = finite_unit(progress);
    match stage {
        PeekBoxStage::Hide => u * 0.999,
        PeekBoxStage::Swat => 1.0 + u * 0.999,
        PeekBoxStage::Pop => 2.0 + u,
    }
}

/// 从 `PropPhase::Active(param)` 解码出「钻纸箱躲猫猫」当前阶段与段内进度 `0.0..=1.0`。
pub fn decode_peek_box_param(param: f32) -> (PeekBoxStage, f32) {
    if !param.is_finite() || param <= 0.0 {
        return (PeekBoxStage::Hide, 0.0);
    }
    if param < 1.0 {
        (PeekBoxStage::Hide, (param / 0.999).clamp(0.0, 1.0))
    } else if param < 2.0 {
        (PeekBoxStage::Swat, ((param - 1.0) / 0.999).clamp(0.0, 1.0))
    } else {
        (PeekBoxStage::Pop, (param - 2.0).clamp(0.0, 1.0))
    }
}

pub(super) fn finite_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
