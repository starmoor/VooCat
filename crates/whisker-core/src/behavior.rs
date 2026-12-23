//! 行为层：决定猫此刻在做什么、往哪走、摆什么姿势，是规则版的行为层。
//! 输入是感知现状、数值与时间，输出是行为、窗口该挪到哪、这一帧的姿态、气泡与待门控 `Flavor` 台词提示。
//! mod 与大模型在它上面加东西，不是替掉它。
//! 子模块导航：类型 `types`、对外控制接口 `api`、照顾变体 `care`、契约 `spec`、状态 `state`、主循环与姿态 `tick`、进入 `enter`、步进 `step`、仲裁 `select`、调制 `modulate`、权重与调试 `weights`、情绪权重 `affect_weights`、游走 `wander`、探头 `peek`、避障 `obstacle`、穿行 `pass`、视线 `gaze`、几何 `geom`、物理 `physical`/`drop`/`jump`/`jump_exec`/`jump_arc`、姿态 `poses`/`jump_pose`、微动作 `micro`/`micro_specs`/`micro_poses`、传染 `contagion`、晕眩 `dizzy`、测试统计 `stats`。

use std::f32::consts::{PI, TAU};

use crate::{
    anim::{INTERACT_DWELL_MS, INTERACT_RANGE},
    event::PeerCat,
    geom::{Point, Rect},
    pose::{BodyMode, CAT_TOP, Emotion, HEAD_CENTER, Pose, Prop},
    stats::Action,
    terrain::{SurfaceId, TerrainMap},
    time::MonoMs,
};

mod affect_weights;
mod api;
mod care;
mod contagion;
mod dizzy;
mod drop;
mod enter;
mod gaze;
mod geom;
mod jump;
mod jump_arc;
mod jump_exec;
mod jump_pose;
pub mod micro;
mod micro_poses;
mod micro_specs;
mod modulate;
mod obstacle;
mod pass;
mod peek;
mod physical;
mod poses;
mod select;
pub mod spec;
pub mod state;
#[cfg(test)]
mod stats;
mod step;
mod tick;
mod types;
mod wander;
mod weights;
use crate::geom::safe_scale;
pub(super) use crate::terrain::FALL_G;
pub use crate::terrain::solve_parabola;
pub use affect_weights::{
    AFFECT_MULT_MAX, AFFECT_MULT_MIN, affect_weight_multiplier, apply_capability_to_action_weights,
    capability_weight_multiplier,
};
pub use care::{CareReaction, care_reaction};
pub use dizzy::{DIZZY_DEFAULT_MS, sample_preview_dizzy};
pub use geom::{clamp_point, floor_y, home_nest};
use geom::{
    clamp_walk_target, grounded_bounds, head_x, head_y, smoothstep, step_toward, step_toward_accum,
    try_current_platform, walk_cycle, within_nuzzle_range,
};
use jump::JUMP_COOLDOWN_MS;
pub use jump::JumpRejectReason;
use jump_arc::RecentSurfaces;
pub use micro::{ActiveMicro, BlendMode, Envelope, MicroGroup, MicroId, MicroRunner, MicroSpec};
pub use modulate::DayPhase;
pub use pass::{DEFAULT_ALLOW_PASS_WITHOUT_EXIT, OccluderStyle, WindowOccluder, WindowPassMode};
use peek::PEEK_COOLDOWN_MS;
pub use peek::PEEK_CUT_X;
pub use poses::sample_preview_pose;
pub use spec::{
    AmbientPolicy, BehaviorMask, BehaviorSpec, ChannelMask, FrameRateTier, GazeOverride,
    HeadingOwner, InterruptPolicy, LocomotionMode, Priority, SupportReq, can_interrupt,
};
use state::StepOutcome;
pub use state::{
    ActionPayload, ActionPlan, ActionRequest, ActionRunner, ActiveAction, CooldownBook,
    FLAVOR_GLOBAL_COOLDOWN_MS, FLAVOR_SPEECH_MS, GroomStyle, JumpArc, JumpPhase, JumpPlan,
    JumpState, LandingEvent, MAX_PLAN_STEPS, PeekState, PlanStep, PounceOutcome, SpeechCue,
    StepFail, TickOutput, WalkPurpose,
};
#[cfg(test)]
pub use stats::BehaviorStats;
pub use types::{Behavior, Bubble, Context, SpeechKind, care_behavior};
use wander::WANDER_RARE_MIN_MS;
pub use wander::WanderFrequency;
pub use weights::{
    ActionWeights, AmbientAction, AmbientPoolDebug, AmbientSlotStatus, USE_FIXED_DEV_WEIGHTS,
};

/// 速度的单位是逻辑像素每秒，乘缩放才是屏幕像素。
const WALK_SPEED: f32 = 85.0;
const CHASE_SPEED: f32 = 320.0;
/// 头离鼠标这么近就扑，逻辑像素。
const POUNCE_RANGE: f32 = 52.0;
/// 鼠标在互动区停留满阈值后，逻辑速度超过这么多才会引起追逐兴趣（逻辑像素/秒）。
const INTEREST_SPEED: f32 = 140.0;
/// 追多久放弃。
const CHASE_PATIENCE_MS: u64 = 7000;
const WATCH_MAX_MS: u64 = 5000;
/// 主人连续活跃这么久，猫才掏键盘；敲完歇一阵再来。
const TYPE_MIN_ACTIVE_MS: u64 = 6000;
const TYPE_MS: u64 = 14000;
pub(super) const TYPE_COOLDOWN_MS: u64 = 90_000;
/// 发呆期节奏：同时驱动敲键盘检查与 `Normal` 模式下的散步间隔。
pub(super) const IDLE_MIN_MS: u64 = 9000;
pub(super) const IDLE_MAX_EXTRA_MS: u64 = 7000;
/// 醒着累计这么久就回窝，猫没耐心。实际时长在这个值的一半到一倍之间随机。
const AWAKE_BUDGET_MS: u64 = 8 * 60_000;
/// 视为高落差坠落的逻辑像素阈值（与 `FlavorReason::Dropped` 共用）。
pub(crate) const HIGH_DROP_LOGICAL_PX: f32 = 180.0;
/// 扑空或高落差落地后尴尬理毛的短窗口时长（10 秒）。
pub(super) const EMBARRASS_GROOM_WINDOW_MS: u64 = 10_000;
/// 尴尬理毛窗口内 `Groom` 候选权重倍率。
pub(super) const EMBARRASS_GROOM_BOOST: f32 = 2.8;
const STRETCH_MS: u64 = 1300;
const POUNCE_MS: u64 = 800;
const SLEEP_MIN_MS: u64 = 20_000;
/// 一觉最多睡这么久，实际在这个值的一半到一倍之间随机。猫打盹，不一睡不起。
const SLEEP_MAX_MS: u64 = 12 * 60_000;
/// 同伴猫互动参数：同屏 900 逻辑像素内互相看到 -> 对看 1.6s -> 追过去 -> 蹭蹭 2.2s -> 冷却 25s。
const PEER_DETECT_RANGE: f32 = 900.0;
const PEER_NUZZLE_RANGE: f32 = 175.0;
const PEER_NUZZLE_RANGE_Y: f32 = 120.0;
const PEER_STOP_OFFSET: f32 = 148.0;
const PEER_GREET_MS: u64 = 1600;
const PEER_NUZZLE_MS: u64 = 2200;
const PEER_COOLDOWN_MS: u64 = 25_000;
pub(super) const GROOM_MIN_MS: u64 = 4500;
pub(super) const GROOM_MAX_EXTRA_MS: u64 = 2500;
pub(super) const GROOM_COOLDOWN_MS: u64 = 35_000;
pub(super) const YAWN_MS: u64 = 1400;
pub(super) const YAWN_COOLDOWN_MS: u64 = 40_000;
pub(super) const KNEAD_MIN_MS: u64 = 6500;
pub(super) const KNEAD_MAX_EXTRA_MS: u64 = 3500;
pub(super) const KNEAD_COOLDOWN_MS: u64 = 45_000;
pub(super) const KNEAD_PET_WINDOW_MS: u64 = 45_000;

pub(super) const MAX_FALL_VY: f32 = 1400.0;
pub(super) const DROP_LANDING_MS: u64 = 180;

#[derive(Debug, Clone)]
pub struct BehaviorState {
    /// 与 `runner.active.behavior` 保持同步，仅在状态切换入口写入。
    pub current: Behavior,
    pub(super) runner: ActionRunner,
    /// 双槽位过程微动作运行时（独立 RNG 流与通道互斥）。
    pub(super) micros: MicroRunner,
    contagion: contagion::ContagionState,
    dizzy: dizzy::DizzyState,
    live_cursor: Option<Point>,
    /// 原地演出位移锁：激活时禁止自主选择 `Walk`/`Jump`/`Peek(ScreenEdge)` 等位移行为（ID-85）。
    stationary_activity_lock: bool,
    /// 对鼠标的兴趣，0 到 1，满了就去追。
    interest: f32,
    /// 光标停留在互动区内的累计毫秒数，满阈值才允许涨兴趣。
    near_cursor_ms: u64,
    /// 主人连续活跃了多久。
    active_ms: u64,
    /// 醒着积累了多久。
    awake_ms: u64,
    awake_budget_ms: u64,
    /// 累了或者醒太久了。话还挂着的时候不算。
    wants_sleep: bool,
    /// 这一觉打算睡多久。
    sleep_budget_ms: u64,
    /// 自主散步频率设置；与发呆 `deadline` 分开计时，避免拉长敲键盘触发周期。
    wander: WanderFrequency,
    wander_idle_ms: u64,
    wander_target_ms: u64,
    /// 朝向。走动、追、扑按前进方向；其余行为在 World 里从动画层同步过来。
    pub facing_left: bool,
    pub bubble: Option<Bubble>,
    /// 待门控 `Flavor` 台词提示及其来源动作（供同 `mono` 下 `Perform` 延后到下一次 `step_actions` 消费，切动作或过期后自动失效）。
    pending_flavor: Option<(Behavior, SpeechCue)>,
    /// 最近一次被摸头、进食与扑空/高落差尴尬的单调时刻（初始 `None`，避免 `MonoMs(0)` 误判）。
    last_pet_at: Option<MonoMs>,
    last_eat_at: Option<MonoMs>,
    pub(super) last_embarrassed_at: Option<MonoMs>,
    /// 最近一次扑击触地结果（供 `World` 消费后写入尘土与命中反馈）。
    pub(super) last_pounce_outcome: Option<PounceOutcome>,
    /// 窝：趴在窝里时窗口左上角的位置（仅在 `WorkFloor` 入睡时更新）。
    pub nest: Point,
    /// 最近 4 次跳跃着陆平台（60 秒内降权防往返）。
    recent_surfaces: RecentSurfaces,
    /// 被不可跳窗口挡住时短暂抬头看窗顶的注视点及截止时刻。
    pub(super) blocked_glance: Option<(Point, MonoMs)>,
    /// 本次行走对当前障碍窗是否探头的单次掷骰缓存，避免每拍重复抽样。
    pub(super) peek_roll: Option<(SurfaceId, bool)>,
    /// 非拖拽打断探头时待退回窗外的 `(窗口, 窗口 X)`。
    pub(super) peek_restore: Option<(SurfaceId, i32)>,
    window_pass: Option<pass::WindowPassState>,
    pass_reject: Option<&'static str>,
    pub(super) walk_stop_reason: Option<&'static str>,
    route_cache: Option<obstacle::BlockerRouteCache>,
    /// 最近一拍 `tick` 判定是否处于 `AmbientPolicy::Quiet`（供 `body_mode` 与 `pose` 单源读取）。
    pub(super) last_ambient_quiet: bool,
    #[cfg(test)]
    pub(super) stats: stats::BehaviorStats,
    rng: u64,
}

impl BehaviorState {
    /// `nest` 是趴在窝里时窗口左上角的位置。`seed` 决定这只猫的节奏。
    pub fn new(nest: Point, seed: u64) -> BehaviorState {
        let mut state = BehaviorState {
            current: Behavior::Idle,
            runner: ActionRunner::new(),
            micros: MicroRunner::new(seed),
            contagion: contagion::ContagionState::default(),
            dizzy: dizzy::DizzyState::new(),
            live_cursor: None,
            stationary_activity_lock: false,
            interest: 0.0,
            near_cursor_ms: 0,
            active_ms: 0,
            awake_ms: 0,
            awake_budget_ms: AWAKE_BUDGET_MS,
            wants_sleep: false,
            sleep_budget_ms: SLEEP_MAX_MS,
            wander: WanderFrequency::default(),
            wander_idle_ms: 0,
            wander_target_ms: WANDER_RARE_MIN_MS,
            facing_left: false,
            bubble: None,
            pending_flavor: None,
            last_pet_at: None,
            last_eat_at: None,
            last_embarrassed_at: None,
            last_pounce_outcome: None,
            nest,
            recent_surfaces: RecentSurfaces::default(),
            blocked_glance: None,
            peek_roll: None,
            peek_restore: None,
            window_pass: None,
            pass_reject: None,
            walk_stop_reason: None,
            route_cache: None,
            last_ambient_quiet: false,
            #[cfg(test)]
            stats: stats::BehaviorStats::default(),
            rng: seed | 1,
        };
        state.awake_budget_ms = AWAKE_BUDGET_MS / 2 + state.next_rand() % (AWAKE_BUDGET_MS / 2);
        state.wander_target_ms = state.roll_wander_target();
        state
    }
}

#[cfg(test)]
mod affect_weights_tests;
#[cfg(test)]
mod care_tests;
#[cfg(test)]
mod embarrass_tests;
#[cfg(test)]
mod micro_ledge_tests;
#[cfg(test)]
mod micro_tests;
#[cfg(test)]
mod spec_tests;
#[cfg(test)]
mod stats_tests;
#[cfg(test)]
mod tests;
