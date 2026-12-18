//! 行为层公共类型：主行为枚举、气泡文案与单拍上下文。

use crate::{
    event::PeerCat,
    geom::Rect,
    perceive::Perception,
    stats::{Action, Needs, Personality},
    terrain::{JumpEnvelope, SurfaceId, TerrainMap},
    time::MonoMs,
};

use super::{ActionWeights, WindowPassMode};

/// 猫在做的事。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behavior {
    /// 趴在窝里睡。
    Sleep,
    /// 醒着但没事：站着或坐着，看鼠标，眨眼。
    Idle,
    /// 沿地面或当前窗顶平台走向某个点。
    Walk,
    /// 盯着鼠标，兴趣在涨。
    Watch,
    /// 追鼠标。
    ChaseCursor,
    /// 追同伴猫。
    ChasePeer,
    /// 扑一下。
    Pounce,
    /// 掏出小键盘，主人敲它也敲。
    Type,
    /// 睡醒伸懒腰。
    Stretch,
    /// 看到同伴猫，停下来互相看一眼。
    Greet,
    /// 跑到同伴身边蹭一蹭。
    Nuzzle,
    /// 被用户拎起拖拽悬空。
    Held,
    /// 松手后受重力下落并完成落地压扁缓冲。
    Drop,
    /// 自主或触发的理毛（抹脸舔爪 / 竖腿舔毛）。
    Groom,
    /// 困倦或醒来时打哈欠。
    Yawn,
    /// 在地面与窗口顶边平台之间做 1-hop 抛物线跳跃。
    Jump,
    /// 躲在地面窗口后方，仅探出头部张望。
    Peek,
    /// 在软垫毛毯上慢节奏交替踩奶。
    Knead,
}

/// 照顾动作到对应主行为的薄映射（R9b 先仅映射 `Stretch`，其余保留冲量与说话）。
pub fn care_behavior(action: Action) -> Option<Behavior> {
    match action {
        Action::Stretch => Some(Behavior::Stretch),
        _ => None,
    }
}

impl Behavior {
    pub fn label(self) -> &'static str {
        self.spec().label
    }
}

/// 发言气泡的交互档位（对应决策 #12）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SpeechKind {
    /// 默认自动消失的普通气泡。
    #[default]
    Passive,
    /// 带克制可互动提示的气泡。
    Interactive,
    /// 需主人点击确认才收起的常驻提醒气泡。
    AckRequired,
}

impl SpeechKind {
    /// 解析命令行或控制协议中的气泡档位名称。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "passive" => Some(Self::Passive),
            "interactive" => Some(Self::Interactive),
            "ack" | "ack-required" | "ack_required" => Some(Self::AckRequired),
            _ => None,
        }
    }
}

/// 一句要说的话、交互档位、可选截止时刻与可选关联提醒 ID（`AckRequired` 为 `None`，常驻不自动过期）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bubble {
    pub text: String,
    pub until: Option<MonoMs>,
    pub kind: SpeechKind,
    pub reminder_id: Option<String>,
}

impl Bubble {
    pub fn is_active(&self, now: MonoMs) -> bool {
        self.until.is_none_or(|until| now <= until)
    }
}

/// 一拍里行为层需要知道的现状。
#[derive(Debug, Clone)]
pub struct Context<'a> {
    pub perception: &'a Perception,
    pub needs: Needs,
    pub personality: Personality,
    /// 当前年龄（月），用于实时计算有效活泼度。
    pub age_months: f32,
    /// 窗口此刻的矩形。
    pub window: Rect,
    /// 可活动范围。
    pub work: Rect,
    pub scale: f32,
    /// 同机其他活着的猫。
    pub peers: &'a [PeerCat],
    /// 当前工作区的单向平台地形图。
    pub terrain: &'a TerrainMap,
    /// 当前绑定的脚下支撑面（`None` 表示悬空或尚未绑定）。
    pub support: Option<SurfaceId>,
    /// 是否启用窗口顶边自主跳跃。
    pub window_terrain: bool,
    /// 是否处于免打扰模式（仅在锚点周边小段空白地活动，不跳跃、不追逐）。
    pub do_not_disturb: bool,
    /// 免打扰模式下围绕锚点的连续空白 `foot_x` 闭区间（`None` 表示原地待机）。
    pub dnd_span: Option<(i32, i32)>,
    /// 当前生效的单跳可达包络（已合并开发期固定开关与调试临时覆写）。
    pub jump_envelope: JumpEnvelope,
    /// 连续多跳规划允许的最大跳数（默认 `MAX_JUMP_HOPS`，调试可在 `1..=6` 调整）。
    pub max_jump_hops: usize,
    /// 当前生效的自主日常动作权重（已合并开发期固定开关与调试临时覆写）。
    pub action_weights: ActionWeights,
    /// 是否处于开发期固定权重模式（为 `true` 时跳过重复动作降权）。
    pub use_fixed_action_weights: bool,
    /// 遇不可跳高窗时的穿行实验模式（仅内存）。
    pub window_pass_mode: WindowPassMode,
    /// 对侧贴屏边无完整落脚空间时是否仍允许钻入窗后（仅内存）。
    pub allow_pass_without_exit: bool,
    /// 当前三元非对称瞬时情绪（平静态为 `Affect::default()`）。
    pub affect: crate::affect::Affect,
}
