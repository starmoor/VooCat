//! World：内核状态机。收 Event 出 Effect，单线程，不碰 OS。
//! 管窗口不跑出工作区、透明处点击穿透、拖动、呼吸眨眼与看向光标；
//! R2 起还养着一个感知状态机，把传感器事件攒成“现在是什么情况”；
//! R3 起由 `Observe` 推进数值与心思，并由 `Observe`/`Tick` 共享的单调水位入口推进动作与微动作层。
//! 子模块导航：事件分发 `events`、调试覆写与诊断 `debug`、运行时表情混合 `expression`、辅助步进与裁剪 `helpers`、番茄钟陪伴模式 `pomodoro`、帧率与姿态合成 `pose`、窗口地形与布局复位 `terrain`、窗顶支撑跟踪与失撑恢复 `support`、单拍推进 `tick`。

use crate::{
    anim::Anim,
    apps::AppInfo,
    behavior::{
        Behavior, BehaviorState, Context as BehaviorContext, FLAVOR_SPEECH_MS, FrameRateTier,
        LandingEvent, SpeechCue, care_behavior, clamp_point, home_nest,
    },
    depart::DepartState,
    effect::Effect,
    event::{Event, PeerCat},
    gaze::{CoverPhase, EyeCover, Gaze, GazeInput, GazeMode, GazeTarget},
    geom::{Point, Rect, floor_y, safe_scale},
    logging::LogLevel,
    mind::{FlavorReason, Mind, MindContext, Reason},
    onboard::{OnboardAct, OnboardState, OnboardStep, OnboardUiSnapshot, OnboardVisual},
    perceive::{Lifecycle, MouseKind, Perception, Signal},
    pose::LandingSurface,
    sound::{SoundCue, SoundGate, SoundGateContext},
    stage_prop::{PropKind, StageProp, StagePropState},
    stats::{Action, BodyState, Stats},
    terrain::{LostReason, SurfaceId, TerrainMap},
    time::local_parts,
    time::{MonoMs, UnixMs},
};

mod debug;
mod events;
mod expression;
mod helpers;
mod pomodoro;
mod pose;
mod support;
mod terrain;
mod tick;
pub use debug::{DebugOverrides, DebugPatch, MAX_DEBUG_JUMP_HOPS, TerrainDebugSummary};
pub use helpers::fit_speech;
use helpers::{pick_area, pick_area_idx};

pub(super) const LANDING_FX_GROUND_MS: u64 = 950;
pub(super) const LANDING_FX_WINDOW_MS: u64 = 340;

/// 右键菜单的选项，顺序就是 `Event::Menu` 回传的下标。
pub const MENU_ITEMS: &[&str] = &[
    "摸摸头",
    "喂食",
    "喂水",
    "玩一会儿",
    "给零食",
    "调试面板…",
    "再看一次开箱",
    "设置…",
    "退出 VooCat",
];
/// 菜单前几项对应的动作，后面依次是调试面板、再看一次开箱、设置与退出。
pub const MENU_ACTIONS: &[Action] = &[
    Action::Pet,
    Action::Eat,
    Action::Drink,
    Action::Play,
    Action::Snack,
];
/// 醒着呼吸待机时的帧间隔，约 30 帧。
const IDLE_FRAME_MS: u64 = 33;
/// 睡着时节奏极缓，降回约 12 帧省电。
const SLEEP_FRAME_MS: u64 = 83;
/// 眨眼很快，期间提到约 60 帧。
const BLINK_FRAME_MS: u64 = 16;
/// 光标贴着猫时提高轮询频率，让它及时变得可点或者可穿透。
const NEAR_POLL_MS: u64 = 16;
/// 走动、追逐、敲键盘、捂眼过渡这些动作拉到约 60 帧。
const ANIM_FRAME_MS: u64 = 16;
/// 光标远离时少查几次。
const FAR_POLL_MS: u64 = 80;
/// “靠近”的范围：窗口四周外扩这么多像素。
const NEAR_MARGIN: i32 = 96;
/// 超过这个时间间隔（如暂停或跳帧）直接贴合目标姿态，不做拖影。
const POSE_SNAP_GAP_MS: u64 = 250;

/// 右键菜单里“调试面板…”、“再看一次开箱”、“设置…”与“退出”的下标。
pub const MENU_DEBUG: usize = MENU_ACTIONS.len();
pub const MENU_REPLAY_ONBOARD: usize = MENU_DEBUG + 1;
pub const MENU_SETTINGS: usize = MENU_REPLAY_ONBOARD + 1;
pub const MENU_QUIT: usize = MENU_SETTINGS + 1;
/// 气泡里一句话最多这么多字，再长会盖住猫。
pub const MAX_SPEECH_CHARS: usize = 48;

/// 实例存档里内核关心的部分。
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub pos: Point,
    pub nest: Point,
    pub needs: crate::stats::Needs,
    pub personality: crate::stats::Personality,
    /// 当前年龄（月），随时间增长但无寿命死亡。
    pub age_months: f32,
    /// 猫咪品种。
    pub breed: crate::stats::Breed,
    /// 上次说喝水提醒的时刻，与今天说没说过早上好。
    pub marks: (Option<crate::time::UnixMs>, Option<crate::time::LocalDay>),
}

/// 双门控失撑宽限状态：记录首次丢失时刻、最近计次时刻、连续次数、原因及快通道是否确认窗口已消失。
#[derive(Debug, Clone, Copy)]
pub(super) struct SupportLost {
    pub since: MonoMs,
    pub last_mono: MonoMs,
    pub count: u8,
    pub reason: LostReason,
    pub vanished: bool,
}

#[derive(Debug, Clone)]
pub struct World {
    /// 窗口左上角在虚拟屏幕上的位置，物理像素。
    pub pos: Point,
    /// 窗口尺寸，物理像素。
    pub size: Point,
    /// 可活动范围，是所有显示器工作区的并集，猫可以跨屏被拖动。
    pub work: Rect,
    /// 每块显示器的工作区。地面线与夹取按窗口所在的那块算，见 `area`。
    areas: Vec<Rect>,
    /// 实例随机种子（用于退出主题等确定性抽样）。
    seed: u64,
    /// 窗口上一次所在的屏。换了屏就把窝搬过去。
    home_area: Rect,
    anim: Anim,
    gaze: Gaze,
    cover: EyeCover,
    last_tick: MonoMs,
    /// 上一次真正执行 `tick` 的单调时刻，用于计算步长与避免首次/倒退跳帧。
    last_tick_at: Option<MonoMs>,
    /// 已见到的最大单调时刻，供无时间戳事件（如 `DragStart`）与 `head_center` 使用。
    last_mono: Option<MonoMs>,
    head_offset: Point,
    cursor: Option<Point>,
    on_body: bool,
    click_through: bool,
    quit: bool,
    /// 感知状态机。鼠标、焦点、在场、电源都在这里。
    perception: Perception,
    /// 这一拍里产生、还没被取走的信号。前 `seen` 个心思已经看过，等运行时来取；
    /// 后面的还没给心思看过，`take_signals` 不碰它们，下一拍现状事件时心思才看。
    signals: Vec<Signal>,
    /// `signals` 里心思已经看过的个数。
    seen: usize,
    /// 最近一次现状事件带来的墙钟。内核自己不会看时间，退出封盘时要靠它。
    last_now: Option<UnixMs>,
    /// 行为层：现在做什么、往哪走、说什么。
    behavior: BehaviorState,
    /// 数值：饥饿、口渴、疲劳、肥胖、开心、健康、肌肉量。
    stats: Stats,
    /// 性格维度（不含静态慵懒），由实例种子稳定生成，随档案持久化。
    personality: crate::stats::Personality,
    /// 年龄（月，无寿命死亡）。
    age_months: f32,
    /// 品种，由实例种子稳定生成并随档案持久化。
    breed: crate::stats::Breed,
    /// 三元非对称瞬时情绪（仅驻留内存，随时间指数衰减回平静）。
    affect: crate::affect::Affect,
    /// 统一 2D 骨骼混合器：跨站/坐/趴无缝过渡，消除姿态切换时的跳变。
    rig_blender: crate::rig::RigBlender,
    current_rig: Option<(MonoMs, crate::rig::RigPose)>,
    /// 上一帧窗口位置与双级滤波后的逻辑像素速度/加速度，用于向主动布娃娃骨架注入拖拽/移动惯性力。
    prev_pos: Point,
    win_vel: [f32; 2],
    win_accel: [f32; 2],
    /// 落地后的临时地面与扬尘渐隐特效计时（950ms，独立于 `Drop` 180ms 压扁缓冲）。
    landing_fx_ms: Option<u64>,
    landing_impact: f32,
    landing_fx_surface: LandingSurface,
    /// 猫脖子上佩戴的饰品/名牌（未来可扩展为换装系统）。
    collar: crate::pose::Collar,
    /// 上一次上报现状的单调时刻，数值按它推进。
    last_observe: Option<MonoMs>,
    /// 心思：规则版的提醒与问候。
    mind: Mind,
    /// 物理像素比逻辑像素。
    scale: f32,
    /// 同机其他活着的猫。
    peers: Vec<PeerCat>,
    /// 外部显式指定的注视目标（优先于同伴对看）。
    explicit_look: Option<Point>,
    /// 首次开箱或重播开箱的五幕状态机。存在期间屏蔽日常行为、心思与拖动。
    onboard: Option<OnboardState>,
    /// 退出离场小木门演出状态机（存在期间屏蔽交互与日常行为，2.0s 硬超时兜底）。
    depart: Option<DepartState>,
    /// 统一舞台道具生命周期追踪器（负责借用入场、激活与打断自动退场）。
    stage_prop: StagePropState,
    /// 当前所在工作区的单向平台地形图（慢通道重建、快通道增量更新）。
    terrain: TerrainMap,
    /// 当前绑定的脚下支撑面标识（悬空或尚未绑定时为 `None`）。
    support: Option<SurfaceId>,
    /// 上一次合法跟随或落地时记录的支撑窗矩形，避免慢通道重建覆盖旧坐标后漏掉瞬移护栏。
    support_rect: Option<Rect>,
    /// 双门控失撑宽限记录。
    support_lost: Option<SupportLost>,
    /// 是否启用窗口顶边单向平台与 100ms 快通道跟踪（对应 `settings.window_terrain`）。
    window_terrain: bool,
    /// 是否处于免打扰模式（隐藏窗顶平台并把活动限制在锚点周边空白地）。
    do_not_disturb: bool,
    /// 免打扰模式下的锚点 `(area_idx, foot_x)`。
    dnd_anchor: Option<(usize, i32)>,
    /// 是否等待落地后重新锁定免打扰锚点（如窗顶切入免打扰下落或松手拖拽后）。
    dnd_anchor_pending: bool,
    /// 注视驱动模式（默认 `Action` 配合动作）。
    gaze_mode: GazeMode,
    /// 快通道检测到被跟踪窗在遮挡窗下方移动时置位，提示运行时触发一次慢通道复核。
    terrain_recheck: bool,
    /// 站在窗顶随窗水平平移时的屏幕空间稳身惯性脉冲（`[-1.0, 1.0]`，正值表示窗口右移、身体向左轻倾）。
    platform_sway: f32,
    /// 声音事件防刷屏与静默总闸（纯确定性单调时钟驱动）。
    sound_gate: SoundGate,
    /// 仅驻留内存的调试临时覆写与开发期固定开关（不写入 `Snapshot`）。
    debug: DebugOverrides,
    /// 番茄钟陪伴模式状态机（仅驻留内存，不写入 `Snapshot`）。
    pomodoro: crate::pomodoro::Pomodoro,
}

impl World {
    /// `seed` 决定这个实例的动画节奏与性格。
    pub fn new(pos: Point, size: Point, work: Rect, seed: u64) -> World {
        let size = Point::new(size.x.max(1), size.y.max(1));
        let mut world = World {
            pos,
            size,
            work,
            areas: vec![work],
            seed,
            home_area: work,
            anim: Anim::new(seed),
            gaze: Gaze::new(seed),
            cover: EyeCover::new(),
            last_tick: MonoMs(0),
            last_tick_at: None,
            last_mono: None,
            head_offset: Point::new(size.x / 2, size.y / 3),
            cursor: None,
            on_body: false,
            click_through: false,
            quit: false,
            perception: Perception::new(),
            signals: Vec::new(),
            seen: 0,
            last_now: None,
            behavior: BehaviorState::new(pos, seed ^ 0x9E37_79B9_7F4A_7C15),
            stats: Stats::default(),
            personality: crate::stats::Personality::from_seed(seed),
            age_months: crate::stats::age_from_seed(seed),
            breed: crate::stats::Breed::from_seed(seed),
            affect: crate::affect::Affect::default(),
            rig_blender: crate::rig::RigBlender::new(),
            current_rig: None,
            prev_pos: pos,
            win_vel: [0.0, 0.0],
            win_accel: [0.0, 0.0],
            landing_fx_ms: None,
            landing_impact: 0.0,
            landing_fx_surface: LandingSurface::Ground,
            collar: crate::pose::Collar::FishTag,
            last_observe: None,
            mind: Mind::new(),
            scale: 1.0,
            peers: Vec::new(),
            explicit_look: None,
            onboard: None,
            depart: None,
            stage_prop: StagePropState::new(),
            terrain: TerrainMap::new(0, work, Rect::new(pos.x, pos.y, size.x, size.y), 1.0),
            support: None,
            support_rect: None,
            support_lost: None,
            window_terrain: true,
            do_not_disturb: false,
            dnd_anchor: None,
            dnd_anchor_pending: false,
            gaze_mode: GazeMode::default(),
            terrain_recheck: false,
            platform_sway: 0.0,
            sound_gate: SoundGate::new(),
            debug: DebugOverrides::default(),
            pomodoro: crate::pomodoro::Pomodoro::new(),
        };
        world.pos = world.clamped(pos);
        world.prev_pos = world.pos;
        world.home_area = world.area();
        let area_idx = pick_area_idx(&world.areas, world.rect());
        world.terrain = TerrainMap::new(area_idx, world.home_area, world.rect(), world.scale);
        if world.pos.y >= floor_y(&world.home_area, &world.rect()) {
            world.support = Some(world.terrain.work_floor().id);
        }
        world
    }

    /// 感知状态，只读。行为层与认知层从这里拿“现在是什么情况”。
    pub fn perception(&self) -> &Perception {
        &self.perception
    }

    /// 取走心思已经反应过的信号：在场变化、回来、连续工作满刻度、睡眠唤醒这些值得反应的事。
    /// 没给心思看过的留着。解锁这类事来自窗口消息，那一轮多半还没到帧点、没有现状事件，
    /// 这时取走就等于把招呼弄丢了。
    pub fn take_signals(&mut self) -> Vec<Signal> {
        let seen = std::mem::take(&mut self.seen);
        self.signals.drain(..seen).collect()
    }

    pub fn is_done(&self) -> bool {
        self.quit
    }

    /// 是否正处于退出小木门离场演出中。
    pub fn is_departing(&self) -> bool {
        self.depart.is_some()
    }

    /// 连续工作的累计毫秒。
    pub fn work_ms(&self) -> u64 {
        self.perception.work_ms()
    }

    /// 窗口此刻是否让鼠标事件穿透。
    pub fn click_through(&self) -> bool {
        self.click_through
    }

    pub fn work(&self) -> Rect {
        self.work
    }

    /// 窗口所在的那块屏的工作区。窗口中心落在哪块就用哪块，落在屏与屏的缝里取重叠最多的。
    /// 行为层的地面线与夹取都用它，不用并集：并集只是拖动时的活动范围。
    pub fn area(&self) -> Rect {
        pick_area(&self.areas, self.rect()).unwrap_or(self.work)
    }

    pub fn areas(&self) -> &[Rect] {
        &self.areas
    }

    pub fn rect(&self) -> Rect {
        Rect::new(self.pos.x, self.pos.y, self.size.x, self.size.y)
    }

    /// 头部中心在屏幕上的位置。
    pub fn head_center(&self) -> Point {
        // 朝左时整只猫左右镜像，头的横坐标也跟着翻，否则视线与转身都拿错基准。
        let head_x = if self.anim.facing_left() {
            self.size.x.saturating_sub(self.head_offset.x)
        } else {
            self.head_offset.x
        };
        // head_offset 是站姿的头；坐着与趴着头在别处，按形态补上差值。
        let stand = crate::pose::HEAD_CENTER;
        let mode = if self.cover.is_active() && !self.behavior.is_physical() {
            crate::pose::BodyMode::Sit
        } else {
            self.behavior.body_mode(self.last_mono.unwrap_or_default())
        };
        let head = mode.head_center();
        let (dx, dy) = (
            (head.0 - stand.0) * self.scale,
            (head.1 - stand.1) * self.scale,
        );
        let dx = if self.anim.facing_left() { -dx } else { dx };
        Point::new(
            self.pos.x.saturating_add(head_x).saturating_add(dx as i32),
            self.pos
                .y
                .saturating_add(self.head_offset.y)
                .saturating_add(dy as i32),
        )
    }

    /// 是否处于首次开箱或重播开箱流程。
    pub fn is_onboarding(&self) -> bool {
        self.onboard.is_some()
    }

    /// 当前开箱所在的幕。
    pub fn onboard_act(&self) -> Option<OnboardAct> {
        self.onboard.as_ref().map(OnboardState::act)
    }

    /// 当前开箱的道具渲染参数。
    pub fn onboard_visual(&self) -> Option<OnboardVisual> {
        self.onboard.as_ref().map(OnboardState::visual)
    }

    /// 当前开箱交互窗同步快照。
    pub fn onboard_ui(&self) -> Option<OnboardUiSnapshot> {
        self.onboard.as_ref().map(OnboardState::ui_snapshot)
    }

    /// 主人做了动作之后猫说一句开心话，同时给主动布娃娃骨架一个轻柔的受抚弹动冲量。
    fn react(&mut self, action: Action) -> Effect {
        self.stats.apply(action);
        let joy = match action {
            Action::Play => 0.30,
            Action::Snack => 0.22,
            Action::Pet => 0.18,
            Action::Eat => 0.15,
            Action::Stretch => 0.10,
            Action::Drink => 0.08,
        };
        self.affect
            .apply_impulse(crate::affect::AffectChannel::Joy, joy);
        self.rig_blender.apply_impulse(0.0, 110.0, 8.0);
        Effect::Speak {
            text: String::new(),
            ms: 3000,
            reason: crate::mind::Reason::Petted { action },
        }
    }

    /// 存档要带走的几样：数值、性格、年龄、品种、位置、窝、心思的进度。
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            pos: self.pos,
            nest: self.behavior.nest,
            needs: self.stats.needs(),
            personality: self.personality,
            age_months: self.age_months,
            breed: self.breed,
            marks: self.mind.marks(),
        }
    }

    /// 载入存档。越界的值由各自的模块收进范围。
    pub fn restore(&mut self, snapshot: Snapshot) {
        self.stats.restore_needs(snapshot.needs);
        self.personality = snapshot.personality.sanitized();
        self.age_months = crate::stats::sanitize_age(snapshot.age_months);
        self.breed = snapshot.breed;
        // 窝也要留在活动范围里，并对齐所在屏的地面线（兼容旧版 R9b 窝底留白 24px 存档）。
        let mut nest = self.clamped(snapshot.nest);
        let nest_idx = pick_area_idx(
            &self.areas,
            Rect::new(nest.x, nest.y, self.size.x, self.size.y),
        );
        let nest_area = self.areas.get(nest_idx).copied().unwrap_or(self.work);
        nest.y = floor_y(
            &nest_area,
            &Rect::new(nest.x, nest.y, self.size.x, self.size.y),
        );
        self.behavior.nest = nest;
        self.pos = self.clamped(snapshot.pos);
        self.behavior
            .cancel_physical(self.last_mono.unwrap_or_default());
        self.reset_motion();
        self.calibrate_support_after_restore();
        self.mind.restore(snapshot.marks.0, snapshot.marks.1);
    }

    /// 数值现状。
    pub fn needs(&self) -> crate::stats::Needs {
        self.stats.needs()
    }

    /// 性格维度。
    pub fn personality(&self) -> crate::stats::Personality {
        self.personality
    }

    /// 当前年龄（月）。
    pub fn age_months(&self) -> f32 {
        self.age_months
    }

    /// 猫咪品种。
    pub fn breed(&self) -> crate::stats::Breed {
        self.breed
    }

    /// 当前三元非对称瞬时情绪。
    pub fn affect(&self) -> crate::affect::Affect {
        self.affect
    }

    /// 向瞬时情绪注入一次脉冲。
    pub fn apply_affect_impulse(&mut self, channel: crate::affect::AffectChannel, delta: f32) {
        self.affect.apply_impulse(channel, delta);
    }

    /// 实时有效活泼度（`3.0..=100.0`）。
    pub fn effective_lively(&self) -> f32 {
        self.personality
            .effective_lively(&self.stats.needs(), self.age_months)
    }

    /// 实时有效慵懒度（`100 - effective_lively`）。
    pub fn effective_lazy(&self) -> f32 {
        self.personality
            .effective_lazy(&self.stats.needs(), self.age_months)
    }

    /// 当前动态性格标签。
    pub fn personality_label(&self) -> &'static str {
        self.personality.label(&self.stats.needs(), self.age_months)
    }

    /// 情绪值，-1 到 1。负的蔫，正的欢（优先返回调试临时覆写）。
    pub fn mood(&self) -> f32 {
        self.debug.mood.unwrap_or_else(|| self.stats.mood())
    }

    /// 让猫说一句话，`ms` 毫秒后收起。睡着时先坐起来：闭着眼说话不像话。
    pub fn say(&mut self, text: impl Into<String>, now: MonoMs, ms: u64) {
        self.say_with_kind(text, crate::behavior::SpeechKind::Passive, now, ms);
    }

    /// 按指定交互档位让猫说一句话；`AckRequired` 常驻不自动收起，需点击确认或显式关闭。
    pub fn say_with_kind(
        &mut self,
        text: impl Into<String>,
        kind: crate::behavior::SpeechKind,
        now: MonoMs,
        ms: u64,
    ) {
        let text: String = text.into();
        let cut = fit_speech(&text);
        self.wake_behavior(now);
        self.behavior.say_with_kind(cut, kind, now, ms);
    }

    /// 立即收起当前发言气泡。
    pub fn dismiss_bubble(&mut self) {
        self.behavior.dismiss_bubble();
    }

    /// 此刻该显示的话及交互档位。
    pub fn speech_bubble(&self, now: MonoMs) -> Option<(&str, crate::behavior::SpeechKind)> {
        if self.depart.is_some() {
            return None;
        }
        if let Some(ob) = &self.onboard {
            return ob
                .speech()
                .map(|text| (text, crate::behavior::SpeechKind::Passive));
        }
        self.behavior
            .bubble
            .as_ref()
            .filter(|b| b.is_active(now))
            .map(|b| (b.text.as_str(), b.kind))
    }

    /// 此刻该显示的话。
    pub fn speech(&self, now: MonoMs) -> Option<&str> {
        self.speech_bubble(now).map(|(text, _)| text)
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Tick { now } => self.tick(now),
            Event::Cursor { pos, on_body } => {
                self.cursor = Some(pos);
                self.on_body = on_body;
                self.sync_facing();
                self.sync_click_through()
            }
            other => self.handle_other(other),
        }
    }
}

#[cfg(test)]
mod tests;
