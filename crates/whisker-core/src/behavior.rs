//! 行为层：决定猫此刻在做什么、往哪走、摆什么姿势，是规则版的行为层。
//! 输入是感知现状、数值与时间，输出是行为、窗口该挪到哪、这一帧的姿态、气泡与待门控 `Flavor` 台词提示。
//! mod 与大模型在它上面加东西，不是替掉它。
//! 子模块导航：契约 `spec`、状态 `state`、进入/步进 `step`、仲裁 `select`、调制 `modulate`、权重与调试 `weights`、游走 `wander`、探头 `peek`、几何 `geom`、物理 `physical`/`drop`/`jump`/`jump_arc`、姿态 `poses`、微动作 `micro`/`micro_specs`/`micro_poses`。

use std::f32::consts::{PI, TAU};

use crate::{
    anim::{INTERACT_DWELL_MS, INTERACT_RANGE},
    event::PeerCat,
    geom::{Point, Rect},
    perceive::Perception,
    pose::{BodyMode, CAT_TOP, Emotion, HEAD_CENTER, Pose, Prop},
    stats::{Action, Needs, Personality},
    terrain::{JumpEnvelope, SurfaceId, TerrainMap},
    time::MonoMs,
};

mod drop;
mod geom;
mod jump;
mod jump_arc;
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
mod step;
mod wander;
mod weights;
pub(crate) use geom::safe_scale;
pub use geom::{clamp_point, floor_y, home_nest};
use geom::{
    clamp_walk_target, grounded_bounds, head_x, head_y, smoothstep, step_toward, step_toward_accum,
    try_current_platform, walk_cycle, within_nuzzle_range,
};
use jump::JUMP_COOLDOWN_MS;
use jump_arc::RecentSurfaces;
pub use jump_arc::solve_parabola;
pub use micro::{ActiveMicro, BlendMode, Envelope, MicroGroup, MicroId, MicroRunner, MicroSpec};
pub use pass::{DEFAULT_ALLOW_PASS_WITHOUT_EXIT, OccluderStyle, WindowOccluder, WindowPassMode};
use peek::PEEK_COOLDOWN_MS;
pub use spec::{
    AmbientPolicy, BehaviorMask, BehaviorSpec, ChannelMask, FrameRateTier, GazeOverride,
    HeadingOwner, InterruptPolicy, LocomotionMode, Priority, SupportReq, can_interrupt,
};
use state::StepOutcome;
pub use state::{
    ActionPayload, ActionPlan, ActionRequest, ActionRunner, ActiveAction, CooldownBook,
    FLAVOR_GLOBAL_COOLDOWN_MS, FLAVOR_SPEECH_MS, GroomStyle, JumpArc, JumpPhase, JumpPlan,
    JumpState, LandingEvent, MAX_PLAN_STEPS, PeekState, PlanStep, SpeechCue, StepFail, TickOutput,
    WalkPurpose,
};
use wander::WANDER_RARE_MIN_MS;
pub use wander::WanderFrequency;
pub use weights::{
    ActionWeights, AmbientAction, AmbientPoolDebug, AmbientSlotStatus, USE_FIXED_DEV_WEIGHTS,
};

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

/// 一句要说的话和它的截止时刻。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bubble {
    pub text: String,
    pub until: MonoMs,
}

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
/// 下落重力与速度限制（逻辑像素，实际步进乘 `safe_scale`）。
pub(super) const FALL_G: f32 = 1800.0;
pub(super) const MAX_FALL_VY: f32 = 1400.0;
pub(super) const DROP_LANDING_MS: u64 = 180;

/// 一拍里行为层需要知道的现状。
#[derive(Debug, Clone)]
pub struct Context<'a> {
    pub perception: &'a Perception,
    pub needs: Needs,
    pub personality: Personality,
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
}

#[derive(Debug, Clone)]
pub struct BehaviorState {
    /// 与 `runner.active.behavior` 保持同步，仅在状态切换入口写入。
    pub current: Behavior,
    pub(super) runner: ActionRunner,
    /// 双槽位过程微动作运行时（独立 RNG 流与通道互斥）。
    pub(super) micros: MicroRunner,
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
    /// 最近一次被摸头与进食的单调时刻（初始 `None`，避免 `MonoMs(0)` 误判 60s 窗口）。
    last_pet_at: Option<MonoMs>,
    last_eat_at: Option<MonoMs>,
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
    route_cache: Option<obstacle::BlockerRouteCache>,
    rng: u64,
}

impl BehaviorState {
    /// `nest` 是趴在窝里时窗口左上角的位置。`seed` 决定这只猫的节奏。
    pub fn new(nest: Point, seed: u64) -> BehaviorState {
        let mut state = BehaviorState {
            current: Behavior::Idle,
            runner: ActionRunner::new(),
            micros: MicroRunner::new(seed),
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
            nest,
            recent_surfaces: RecentSurfaces::default(),
            blocked_glance: None,
            peek_roll: None,
            peek_restore: None,
            window_pass: None,
            pass_reject: None,
            route_cache: None,
            rng: seed | 1,
        };
        state.awake_budget_ms = AWAKE_BUDGET_MS / 2 + state.next_rand() % (AWAKE_BUDGET_MS / 2);
        state.wander_target_ms = state.roll_wander_target();
        state
    }

    pub fn wander(&self) -> WanderFrequency {
        self.wander
    }

    /// 更改自主散步频率并重掷下一次散步等待时长。
    pub fn set_wander(&mut self, mode: WanderFrequency) {
        if self.wander != mode {
            self.wander = mode;
            self.wander_idle_ms = 0;
            self.wander_target_ms = self.roll_wander_target();
        }
    }

    pub(super) fn roll_wander_target(&mut self) -> u64 {
        let r = self.next_rand();
        self.wander.roll_delay(r)
    }

    /// 说一句话，`ms` 毫秒后自己收起。
    pub fn say(&mut self, text: impl Into<String>, now: MonoMs, ms: u64) {
        self.bubble = Some(Bubble {
            text: text.into(),
            until: MonoMs(now.0.saturating_add(ms)),
        });
    }

    /// 此刻该显示的话。过期的顺手清掉。
    pub fn bubble(&mut self, now: MonoMs) -> Option<&str> {
        if self.bubble.as_ref().is_some_and(|b| now > b.until) {
            self.bubble = None;
        }
        self.bubble.as_ref().map(|b| b.text.as_str())
    }

    /// 叫醒。睡着时坐起来发一会儿呆，别的行为不动。
    pub fn wake(&mut self, now: MonoMs, _ctx: &Context) {
        if self.current == Behavior::Sleep {
            self.runner.plan.clear();
            self.enter_idle(now);
        }
    }

    /// 外部请求让猫做一件短事（如伸懒腰）。遵守白名单与打断契约，暂不可切时写入单槽待办。
    pub fn perform(&mut self, behavior: Behavior, now: MonoMs, ctx: &Context) {
        self.submit_external(behavior, now, ctx);
    }

    /// 输密码捂眼时立刻停下当前活动并保持安静；睡觉、被拎起、下落与跳跃不被中断。
    pub fn stop_for_privacy(&mut self, now: MonoMs) {
        if self.current.suppresses_password_cover() {
            return;
        }
        self.record_peek_exit_if_needed();
        self.peek_roll = None;
        self.window_pass.take_if(|p| !p.inside);
        self.runner.clear_queue();
        self.micros.clear();
        self.pending_flavor = None;
        self.runner.active = ActiveAction::idle(now, MonoMs(now.0.saturating_add(IDLE_MIN_MS)));
        self.current = Behavior::Idle;
        self.wander_idle_ms = 0;
        self.interest = 0.0;
        self.near_cursor_ms = 0;
        self.active_ms = 0;
        self.bubble = None;
    }

    /// 立即清空活跃微动作与挂起风味台词（如物理强制态下密码框刚聚焦时）。
    pub fn clear_micros(&mut self) {
        self.micros.clear();
        self.pending_flavor = None;
    }

    /// 记录一次照顾动作，供 `Groom` / 微动作 60 秒窗口调制。
    pub fn note_action(&mut self, action: Action, now: MonoMs) {
        match action {
            Action::Pet => self.last_pet_at = Some(now),
            Action::Eat | Action::Snack => self.last_eat_at = Some(now),
            _ => {}
        }
    }

    pub fn is_held(&self) -> bool {
        self.current == Behavior::Held
    }

    pub fn is_physical(&self) -> bool {
        self.current.is_physical()
    }

    pub fn suppresses_password_cover(&self) -> bool {
        self.current.suppresses_password_cover()
    }

    /// 当前是否正在回窝行走。
    pub fn is_walking_to_nest(&self) -> bool {
        self.runner.active.is_walking_to_nest()
    }

    pub(super) fn groom_total_s(&self) -> f32 {
        match (self.runner.active.started, self.runner.active.deadline) {
            (Some(s), Some(d)) if d > s => (d.0 - s.0) as f32 / 1000.0,
            _ => 5.0,
        }
    }

    /// 当前动作交给注视状态机的统一视线覆盖（与 `apply_groom` 共用 `hind_antenna` 淡入淡出权重）。
    pub fn gaze_override(&self, now: MonoMs) -> GazeOverride {
        if self.current == Behavior::Sleep {
            return GazeOverride::Suppress;
        }
        // 起跳助跑、蓄力、飞行与落地前半程优先盯住跳跃目的地，不被微动作或光标打断。
        if let ActionPayload::Jump(j) = self.runner.active.payload {
            let look_target = match j.phase {
                JumpPhase::Anticipation | JumpPhase::Flight => true,
                JumpPhase::Landing => j.phase_ms.saturating_mul(2) < j.phase_dur_ms,
            };
            if look_target {
                return GazeOverride::Point(j.plan.land_foot);
            }
        }
        if self.runner.active.is_jump_approach()
            && let Some(next) = self.runner.plan.peek()
            && let ActionPayload::Jump(j) = next.payload
        {
            return GazeOverride::Point(j.plan.land_foot);
        }
        let (hind_antenna, groom_w) = if matches!(
            self.runner.active.payload,
            ActionPayload::Groom {
                style: GroomStyle::HindLeg
            }
        ) {
            let t = self.runner.active.elapsed_ms(now) as f32 / 1000.0;
            let total_s = self.groom_total_s();
            (
                poses::groom_hind_antenna(t, total_s),
                poses::groom_fade_weight(t, total_s),
            )
        } else {
            (0.0, 0.0)
        };
        if let Some(ov) = self.micros.gaze_override(self.facing_left, hind_antenna) {
            return ov;
        }
        if let Some((pt, until)) = self.blocked_glance
            && now <= until
        {
            return GazeOverride::Point(pt);
        }
        if matches!(
            self.current,
            Behavior::Greet | Behavior::ChasePeer | Behavior::Nuzzle
        ) && let Some((_, head)) = self.runner.active.peer()
        {
            return GazeOverride::Point(head);
        }
        if groom_w > 0.2 {
            return GazeOverride::Fixed(-0.92, 0.92);
        }
        if matches!(
            self.runner.active.payload,
            ActionPayload::Groom {
                style: GroomStyle::FacePaw
            }
        ) {
            return GazeOverride::Fixed(
                geom::local_to_pose_gaze_x(0.42, self.facing_left, 0.0),
                0.45,
            );
        }
        self.current.base_gaze_override()
    }

    /// 当前动作请求的帧率档位（有活跃微动作时临时升至 60fps）。
    pub fn frame_rate_tier(&self) -> FrameRateTier {
        if self.micros.has_active() {
            FrameRateTier::Full60
        } else {
            self.current.spec().frame_rate
        }
    }

    /// 这个行为要不要满帧。
    pub fn is_animated(&self) -> bool {
        self.frame_rate_tier() == FrameRateTier::Full60
    }

    /// 行为自带朝向，不跟光标翻身；仅 `AnimCursor` 归动画层。
    pub fn has_heading(&self) -> bool {
        self.current.spec().heading != HeadingOwner::AnimCursor
    }

    /// 是否正在理毛。
    pub fn is_grooming(&self) -> bool {
        self.current == Behavior::Groom
    }

    /// 仅单调推进单一步进水位；若 `mono <= last_step_at` 返回 `None`（避免同拍双倍步进）。
    pub fn advance_clock(&mut self, mono: MonoMs) -> Option<u64> {
        self.runner.advance_clock(mono)
    }

    /// 重置单调步进水位并清空微动作槽位（用于开箱起止）。
    pub fn reset_clock(&mut self) {
        self.runner.reset_clock();
        self.micros.clear();
        self.pending_flavor = None;
    }

    /// 取出并清空暂存的 `Flavor` 台词提示（仅当仍归属当前动作时返回）。
    pub fn take_flavor_cue(&mut self) -> Option<SpeechCue> {
        self.pending_flavor
            .take()
            .and_then(|(owner, cue)| (owner == self.current).then_some(cue))
    }

    /// 取出并清空带来源动作的暂存 `Flavor` 项，供 `World::step_actions` 跨单拍步进校验。
    pub(crate) fn take_flavor_entry(&mut self) -> Option<(Behavior, SpeechCue)> {
        self.pending_flavor.take()
    }

    /// 按显式 `dt_ms` 推进一拍。返回窗口新位置与落地事件。
    pub fn tick(&mut self, now: MonoMs, dt_ms: u64, ctx: &Context) -> TickOutput {
        self.runner.active.ensure_started(now);
        let dt_slow = dt_ms.min(5000);
        let dt_clamped = dt_ms.min(250);
        let dt = dt_clamped as f32 / 1000.0;
        let p = ctx.perception;

        // 走到一半显示器布局或窗顶边界可能变了，旧目标落在支撑范围外就永远走不到。
        // 仅在当前支撑面有效时重夹，避免失撑宽限期内把 Walk.target 覆写为原地而误判抵达。
        if try_current_platform(ctx).is_some()
            && let ActionPayload::Walk { target, .. } = &mut self.runner.active.payload
        {
            *target = clamp_walk_target(*target, ctx);
        }

        // 慢节奏计时沿用 <= 5000ms 上限，保持既有大步长测试与节奏一致。
        if p.activity > 0.3 {
            self.active_ms = self.active_ms.saturating_add(dt_slow);
        } else if p.activity < 0.05 {
            self.active_ms = 0;
        }
        if self.current != Behavior::Sleep {
            self.awake_ms = self.awake_ms.saturating_add(dt_slow);
        }
        if self.current == Behavior::Idle {
            self.wander_idle_ms = self.wander_idle_ms.saturating_add(dt_slow);
        }

        // 话还挂在头上的时候不起回窝的念头，防止刚叫醒下一拍又睡回。
        let speaking = self.bubble.as_ref().is_some_and(|b| now <= b.until);
        self.wants_sleep =
            !speaking && (ctx.needs.fatigue >= 70.0 || self.awake_ms >= self.awake_budget_ms);

        // 光标互动兴趣：安静模式下不攒兴趣；常规下需先在互动区内停留满阈值且晃动够快。
        let policy = self.ambient_policy(ctx);
        let head = self.body_mode(now).head_center();
        let scale = safe_scale(ctx.scale);
        let attentive = matches!(self.current, Behavior::Idle | Behavior::Watch);
        let anchor_x = ctx.window.x.saturating_add(ctx.window.w / 2) as f32;
        let anchor_y = head_y(ctx, head) as f32;
        let near_cursor = policy != AmbientPolicy::Quiet
            && !ctx.do_not_disturb
            && attentive
            && p.input_available
            && p.cursor.is_some_and(|c| {
                let d = (c.x as f32 - anchor_x).hypot(c.y as f32 - anchor_y);
                d.is_finite() && d <= INTERACT_RANGE * scale
            });
        if near_cursor {
            self.near_cursor_ms = self.near_cursor_ms.saturating_add(dt_clamped);
        } else {
            self.near_cursor_ms = self
                .near_cursor_ms
                .saturating_sub(dt_clamped.saturating_mul(3));
        }
        let speed_logical = p.cursor_speed / scale;
        let exciting = near_cursor
            && self.near_cursor_ms >= INTERACT_DWELL_MS
            && speed_logical > INTEREST_SPEED;
        if exciting {
            let rate = modulate::chase_mod(&ctx.personality, &ctx.needs);
            self.interest = (self.interest + dt * rate * (0.3 + speed_logical / 900.0)).min(1.0);
        } else if !matches!(self.current, Behavior::ChaseCursor | Behavior::Pounce) {
            self.interest = (self.interest - dt * 0.4).max(0.0);
        }

        if self.current != Behavior::Walk && self.window_pass.is_some() {
            self.refresh_sheltered_window_pass(ctx, false);
        }
        // 步骤 2：消费单槽待办请求。
        self.drain_pending(now, ctx);

        // 步骤 3–5：若当前为 Idle，先做选择；切入新动作后立刻推进首帧位移与朝向。
        if self.current == Behavior::Idle {
            let expired = self.runner.active.is_expired(now);
            self.select_next(now, ctx, expired);
            if self.current != Behavior::Idle {
                let (out, outcome) = self.tick_active(now, dt_clamped, ctx, policy, true);
                match outcome {
                    StepOutcome::Transition(step) => self.enter_step(step, now, ctx),
                    StepOutcome::Continue => self.tick_micros(now, dt_clamped, ctx, policy),
                    StepOutcome::Done => self.advance_plan_or_select(now, ctx),
                    StepOutcome::Failed => {
                        if self.runner.active.on_fail == StepFail::Abort {
                            self.runner.plan.clear();
                        }
                        self.enter_idle(now);
                    }
                }
                return out;
            }
            self.tick_micros(now, dt_clamped, ctx, policy);
            return TickOutput::default();
        }

        let (out, outcome) = self.tick_active(now, dt_clamped, ctx, policy, false);
        match outcome {
            StepOutcome::Continue => {
                self.check_preempt(now, ctx, policy);
                self.tick_micros(now, dt_clamped, ctx, policy);
            }
            StepOutcome::Transition(step) => {
                self.enter_step(step, now, ctx);
            }
            StepOutcome::Done => {
                self.advance_plan_or_select(now, ctx);
            }
            StepOutcome::Failed => {
                if self.runner.active.on_fail == StepFail::Abort {
                    self.runner.plan.clear();
                }
                self.advance_plan_or_select(now, ctx);
            }
        }
        out
    }

    /// 此刻的身体形态。发呆超过 5 秒就坐下，与 `pose` 里的画法一致。
    pub fn body_mode(&self, now: MonoMs) -> BodyMode {
        let t = self.runner.active.elapsed_ms(now) as f32 / 1000.0;
        match self.current {
            Behavior::Sleep => BodyMode::Lie,
            Behavior::Watch | Behavior::Type | Behavior::Groom | Behavior::Yawn => BodyMode::Sit,
            Behavior::Idle if t > 5.0 => BodyMode::Sit,
            _ => BodyMode::Stand,
        }
    }

    /// 此刻头在屏幕上的位置，物理像素。
    pub fn head_center(&self, now: MonoMs, ctx: &Context) -> Point {
        let head = self.body_mode(now).head_center();
        Point::new(head_x(ctx, self.facing_left, head), head_y(ctx, head))
    }

    pub fn pose(&self, now: MonoMs, base: &Pose) -> Pose {
        let t = self.runner.active.elapsed_ms(now) as f32 / 1000.0;
        let mut pose = *base;
        if self.has_heading() {
            pose.flip = self.facing_left;
        }
        pose.paw_lift = [0.0; 2];
        pose.prop = Prop::None;
        match self.current {
            Behavior::Idle => {
                pose.mode = if t > 5.0 {
                    BodyMode::Sit
                } else {
                    BodyMode::Stand
                };
                let breathe = (t * 1.4).sin();
                pose.spine_arch = 0.04 * breathe;
                pose.tail_wag = (t * 1.5).sin() * 14.0 + (t * 0.6).cos() * 4.0;
                pose.tail_lift = 4.0 * (t * 0.9).sin();
                pose.pupil_scale = 1.0;
            }
            _ => self.apply_active_pose(t, &mut pose),
        }
        self.micros.apply(&mut pose);
        pose
    }

    pub(super) fn next_rand(&mut self) -> u64 {
        crate::xorshift64(&mut self.rng)
    }

    /// 严格落在 `[0, 1)` 内的 53 位精度均匀随机浮点数。
    pub(super) fn next_unit_f64(&mut self) -> f64 {
        crate::next_unit_f64(&mut self.rng)
    }

    pub(super) fn roll_groom_style(&mut self) -> GroomStyle {
        if self.next_rand() % 100 < 55 {
            GroomStyle::FacePaw
        } else {
            GroomStyle::HindLeg
        }
    }
}

#[cfg(test)]
mod micro_tests;
#[cfg(test)]
mod tests;
