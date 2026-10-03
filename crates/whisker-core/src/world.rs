//! World：内核状态机。收 Event 出 Effect，单线程，不碰 OS。
//! 管窗口不跑出工作区、透明处点击穿透、拖动、呼吸眨眼与看向光标；
//! R2 起还养着一个感知状态机，把传感器事件攒成“现在是什么情况”；
//! R3 起每拍现状事件还推进数值与行为层，行为层要挪窗口时出 `MoveWindow`。

use crate::{
    anim::Anim,
    apps::AppInfo,
    behavior::{Behavior, BehaviorState, Context as BehaviorContext, clamp_point, home_nest},
    effect::Effect,
    event::{Event, PeerCat},
    gaze::{CoverPhase, EyeCover, Gaze, GazeInput, GazeTarget},
    geom::{Point, Rect},
    logging::LogLevel,
    mind::{Mind, MindContext},
    onboard::{OnboardAct, OnboardState, OnboardStep, OnboardUiSnapshot, OnboardVisual},
    perceive::{Lifecycle, MouseKind, Perception, Signal},
    stats::{Action, BodyState, Stats},
    time::local_parts,
    time::{MonoMs, UnixMs},
};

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
/// 连续姿态平滑的时间常数，毫秒。肢体动作兼顾顺滑与跟手。
const POSE_SMOOTH_TAU_MS: f32 = 38.0;
/// 视线平滑的时间常数，毫秒。比肢体更灵敏。
const GAZE_SMOOTH_TAU_MS: f32 = 28.0;
/// 超过这个时间间隔（如暂停或跳帧）直接贴合目标姿态，不做拖影。
const POSE_SNAP_GAP_MS: u64 = 250;
/// 拖拽松手后向下轻微坠落的逻辑像素距离（再乘缩放并夹在工作区底边以内）。
const DROP_OFFSET_Y: f32 = 44.0;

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
    /// 上次说喝水提醒的时刻，与今天说没说过早上好。
    pub marks: (Option<crate::time::UnixMs>, Option<crate::time::LocalDay>),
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
    /// 窗口上一次所在的屏。换了屏就把窝搬过去。
    home_area: Rect,
    anim: Anim,
    gaze: Gaze,
    cover: EyeCover,
    last_tick: MonoMs,
    head_offset: Point,
    cursor: Option<Point>,
    on_body: bool,
    click_through: bool,
    dragging: bool,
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
    /// 性格维度，由实例种子稳定生成，随档案持久化。
    personality: crate::stats::Personality,
    /// 上一拍平滑后的姿态及其时刻，用于行为切换和 60fps 帧间过渡。
    smoothed_pose: Option<(MonoMs, crate::pose::Pose)>,
    /// 统一 2D 骨骼混合器：跨站/坐/趴无缝过渡，消除姿态切换时的跳变。
    rig_blender: crate::rig::RigBlender,
    current_rig: Option<(MonoMs, crate::rig::RigPose)>,
    /// 上一帧窗口位置与平滑后的逻辑像素速度，用于向主动布娃娃骨架注入拖拽/移动惯性力。
    prev_pos: Point,
    win_vel: [f32; 2],
    /// 松手后向下轻微坠落的目标纵坐标（物理像素）。到达后触发压扁缓冲与临时地面渐隐特效。
    fall_target_y: Option<i32>,
    fall_vy: f32,
    landing_fx_ms: Option<u64>,
    landing_impact: f32,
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
            home_area: work,
            anim: Anim::new(seed),
            gaze: Gaze::new(seed),
            cover: EyeCover::new(),
            last_tick: MonoMs(0),
            head_offset: Point::new(size.x / 2, size.y / 3),
            cursor: None,
            on_body: false,
            click_through: false,
            dragging: false,
            quit: false,
            perception: Perception::new(),
            signals: Vec::new(),
            seen: 0,
            last_now: None,
            behavior: BehaviorState::new(pos, seed ^ 0x9E37_79B9_7F4A_7C15),
            stats: Stats::default(),
            personality: crate::stats::Personality::from_seed(seed),
            smoothed_pose: None,
            rig_blender: crate::rig::RigBlender::new(),
            current_rig: None,
            prev_pos: pos,
            win_vel: [0.0, 0.0],
            fall_target_y: None,
            fall_vy: 0.0,
            landing_fx_ms: None,
            landing_impact: 0.0,
            collar: crate::pose::Collar::FishTag,
            last_observe: None,
            mind: Mind::new(),
            scale: 1.0,
            peers: Vec::new(),
            explicit_look: None,
            onboard: None,
        };
        world.pos = world.clamped(pos);
        world.prev_pos = world.pos;
        world.home_area = world.area();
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
            self.size.x - self.head_offset.x
        } else {
            self.head_offset.x
        };
        // head_offset 是站姿的头；坐着与趴着头在别处，按形态补上差值。
        let stand = crate::pose::HEAD_CENTER;
        let mode = if self.cover.is_active() {
            crate::pose::BodyMode::Sit
        } else {
            self.behavior
                .body_mode(self.last_observe.unwrap_or_default())
        };
        let head = mode.head_center();
        let (dx, dy) = (
            (head.0 - stand.0) * self.scale,
            (head.1 - stand.1) * self.scale,
        );
        let dx = if self.anim.facing_left() { -dx } else { dx };
        Point::new(
            self.pos.x + head_x + dx as i32,
            self.pos.y + self.head_offset.y + dy as i32,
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

    /// 动画帧的间隔：动作、拖拽、坠落、落地特效、骨架回弹、开箱与眨眼 60fps，醒着待机 30fps，深睡 12fps。
    fn frame_interval(&self) -> u64 {
        if self.onboard.is_some()
            || self.dragging
            || self.fall_target_y.is_some()
            || self.landing_fx_ms.is_some()
            || self.behavior.is_animated()
            || self.cover.is_animating(self.last_tick)
            || self.rig_blender.is_settling()
        {
            ANIM_FRAME_MS
        } else if self.anim.is_blinking() {
            BLINK_FRAME_MS
        } else if self.behavior.current == Behavior::Sleep {
            SLEEP_FRAME_MS
        } else {
            IDLE_FRAME_MS
        }
    }

    /// 光标轮询的间隔。光标贴着窗口时查得勤，让它及时变得可点或可穿透。
    fn poll_interval(&self) -> u64 {
        if self.cursor_near() {
            NEAR_POLL_MS
        } else {
            FAR_POLL_MS
        }
    }

    /// 距下一帧的毫秒数，到点是 0。
    pub fn ms_until_frame(&self, last_tick: MonoMs, now: MonoMs) -> u64 {
        MonoMs(last_tick.0.saturating_add(self.frame_interval()))
            .0
            .saturating_sub(now.0)
    }

    /// 距离下一次需要醒来的毫秒数：最晚睡到下一帧，中间每隔一个光标轮询间隔醒一次。
    /// 醒得比帧早是常态，那时只轮询光标；要不要推进节拍由 `tick_due` 说了算。
    pub fn ms_until_wake(&self, last_tick: MonoMs, now: MonoMs) -> u64 {
        self.ms_until_frame(last_tick, now)
            .min(self.poll_interval())
            .max(1)
    }

    /// 现在要不要推进节拍。帧间隔没走完就不推进：光标轮询和窗口消息都会把主循环提前叫醒，
    /// 它们只改状态，不该多画一帧。`last_tick` 为 None 表示还没节拍过。
    pub fn tick_due(&self, last_tick: Option<MonoMs>, now: MonoMs) -> bool {
        last_tick.is_none_or(|last_tick| self.ms_until_frame(last_tick, now) == 0)
    }

    /// 未经平滑的目标姿态：呼吸、眨眼、视线来自动画层，开箱或行为层提供动作，拖拽悬空、坠落、落地地面与捂眼叠加在最上层。
    fn raw_pose(&self, now: MonoMs) -> crate::pose::Pose {
        if let Some(ob) = &self.onboard {
            return ob.pose(&self.anim.pose(now));
        }
        let mut pose = self.behavior.pose(now, &self.anim.pose(now));
        pose.collar = self.collar;
        if self.dragging {
            pose.mode = crate::pose::BodyMode::Stand;
            pose.prop = crate::pose::Prop::None;
            pose.dangle = 1.0;
            pose.spine_arch = -0.18;
            pose.body_tilt = 0.0;
            pose.body_squash = 1.06;
            pose.body_dx = 0.0;
            pose.body_dy = 0.0;
            pose.head_dx = 0.0;
            pose.head_dy = -2.0;
            pose.head_tilt = 0.0;
            pose.head_dip = 0.0;
            pose.hind_antenna = 0.0;
            pose.tongue_out = 0.0;
            pose.leg_dx = [0.0; 4];
            pose.leg_lift = [0.0; 4];
            pose.paw_lift = [0.0; 2];
            pose.eye_open = 1.0;
            pose.ear_l = -14.0;
            pose.ear_r = -14.0;
            pose.paw_spread = 0.55;
            pose.pupil_scale = 1.22;
            pose.emotion = crate::pose::Emotion::Curious;
            pose.cover_eyes = 0.0;
            pose.cover_peek = 0.0;
            return pose;
        }
        if self.fall_target_y.is_some() {
            pose.mode = crate::pose::BodyMode::Stand;
            pose.prop = crate::pose::Prop::None;
            pose.dangle = 0.72;
            pose.spine_arch = -0.15;
            pose.body_squash = 1.12;
            pose.body_dy = -3.0;
            pose.head_dy = -2.0;
            pose.head_dip = 0.0;
            pose.hind_antenna = 0.0;
            pose.tongue_out = 0.0;
            pose.eye_open = 1.0;
            pose.ear_l = -18.0;
            pose.ear_r = -18.0;
            pose.tail_lift = 24.0;
            pose.paw_spread = 0.8;
            pose.pupil_scale = 1.28;
            pose.emotion = crate::pose::Emotion::Curious;
            return pose;
        }
        if let Some(ms) = self.landing_fx_ms {
            let t = ms as f32;
            // 落地瞬间显现临时地面，短暂停留后柔和渐隐消失；扬尘在前 420ms 散开。
            let ground_alpha = if t < 80.0 {
                t / 80.0
            } else if t < 380.0 {
                1.0
            } else {
                (1.0 - (t - 380.0) / 570.0).clamp(0.0, 1.0)
            };
            let dust = (1.0 - t / 420.0).clamp(0.0, 1.0) * self.landing_impact;
            pose.ground_alpha = ground_alpha;
            pose.landing_dust = dust;
        }
        if self.cover.is_active() {
            let (cover_eyes, cover_peek) = self.cover.pose_values(now);
            pose.mode = crate::pose::BodyMode::Sit;
            pose.prop = crate::pose::Prop::None;
            pose.paw_lift = [0.0; 2];
            pose.leg_dx = [0.0; 4];
            pose.leg_lift = [0.0; 4];
            pose.cover_eyes = cover_eyes;
            pose.cover_peek = cover_peek;
            match self.cover.phase() {
                CoverPhase::Covering => {
                    pose.eye_open = 0.0;
                    pose.gaze_x = 0.0;
                    pose.gaze_y = 0.0;
                }
                CoverPhase::Peeking => {
                    pose.eye_open = 1.0;
                }
                CoverPhase::Lowering | CoverPhase::Off => {}
            }
        }
        pose
    }

    /// 这一刻的姿态：若刚经过本拍 `Tick`，返回平滑过渡后的连续姿态，否则返回原始目标姿态。
    pub fn pose(&self, now: MonoMs) -> crate::pose::Pose {
        if let Some((at, smoothed)) = self.smoothed_pose
            && at == now
        {
            return smoothed;
        }
        self.raw_pose(now)
    }

    /// 这一刻的 2D 骨骼姿态：跨站/坐/趴连续弹簧混合后的结果。
    pub fn rig_pose(&self, now: MonoMs) -> crate::rig::RigPose {
        if let Some((at, rig)) = self.current_rig
            && at == now
        {
            return rig;
        }
        crate::rig::RigPose::from_pose(&self.pose(now))
    }

    /// 设定或清除外部注视目标（如开箱铭牌或指定点）。
    pub fn look_at(&mut self, target: Option<Point>) {
        self.explicit_look = target;
        self.sync_external_gaze();
    }

    /// 当前感知到的同机同伴猫列表。
    pub fn peers(&self) -> &[PeerCat] {
        &self.peers
    }

    /// 此刻的注视目标种类。
    pub fn gaze_target(&self) -> GazeTarget {
        self.gaze.target()
    }

    /// 此刻的输密码捂眼阶段。
    pub fn cover_phase(&self) -> CoverPhase {
        self.cover.phase()
    }

    /// 猫此刻在做什么。
    pub fn behavior(&self) -> Behavior {
        self.behavior.current
    }

    /// 当前脖子上的饰品/名牌。
    pub fn collar(&self) -> crate::pose::Collar {
        self.collar
    }

    /// 更换脖子上的饰品/名牌。
    pub fn set_collar(&mut self, collar: crate::pose::Collar) {
        self.collar = collar;
    }

    /// 主人做了动作之后猫说一句开心话，同时给主动布娃娃骨架一个轻柔的受抚弹动冲量。
    fn react(&mut self, action: Action) -> Effect {
        self.stats.apply(action);
        self.rig_blender.apply_impulse(0.0, 110.0, 8.0);
        Effect::Speak {
            text: String::new(),
            ms: 3000,
            reason: crate::mind::Reason::Petted { action },
        }
    }

    /// 存档要带走的几样：数值、性格、位置、窝、心思的进度。
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            pos: self.pos,
            nest: self.behavior.nest,
            needs: self.stats.needs(),
            personality: self.personality,
            marks: self.mind.marks(),
        }
    }

    /// 载入存档。越界的值由各自的模块收进范围。
    pub fn restore(&mut self, snapshot: Snapshot) {
        self.stats.restore_needs(snapshot.needs);
        self.personality = snapshot.personality.sanitized();
        // 窝也要留在活动范围里，显示器拔掉之后猫才不会睡到屏幕外面。
        self.behavior.nest = self.clamped(snapshot.nest);
        self.pos = self.clamped(snapshot.pos);
        self.prev_pos = self.pos;
        self.win_vel = [0.0, 0.0];
        self.fall_target_y = None;
        self.fall_vy = 0.0;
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

    /// 情绪值，-1 到 1。负的蔫，正的欢。
    pub fn mood(&self) -> f32 {
        self.stats.mood()
    }

    /// 让猫说一句话，`ms` 毫秒后收起。睡着时先坐起来：闭着眼说话不像话。
    pub fn say(&mut self, text: impl Into<String>, now: MonoMs, ms: u64) {
        let text: String = text.into();
        let cut = fit_speech(&text);
        let ctx = BehaviorContext {
            perception: &self.perception,
            needs: self.stats.needs(),
            window: self.rect(),
            work: self.area(),
            scale: self.scale,
            peers: &self.peers,
        };
        self.behavior.wake(now, &ctx);
        self.behavior.say(cut, now, ms);
    }

    /// 此刻该显示的话。
    pub fn speech(&self, now: MonoMs) -> Option<&str> {
        if let Some(ob) = &self.onboard {
            return ob.speech();
        }
        self.behavior
            .bubble
            .as_ref()
            .filter(|b| now <= b.until)
            .map(|b| b.text.as_str())
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Tick { now } => self.tick(now),
            Event::Cursor { pos, on_body } => {
                self.cursor = Some(pos);
                self.on_body = on_body;
                if !self.cover.is_active() {
                    self.anim.face_cursor(pos, self.head_center());
                }
                self.sync_facing();
                self.sync_click_through()
            }
            Event::DragStart { .. } => {
                if self.onboard.is_some() {
                    let area = self.area();
                    let size = self.size;
                    let step = self
                        .onboard
                        .as_mut()
                        .map(|ob| ob.on_cat_click(area, size))
                        .unwrap_or_default();
                    return self.apply_onboard_step(step);
                }
                self.dragging = true;
                self.fall_target_y = None;
                self.fall_vy = 0.0;
                self.landing_fx_ms = None;
                // 状态与发出去的效果一起改，之后的光标事件与节拍才不会重复发同一条效果。
                self.click_through = false;
                vec![
                    Effect::CaptureMouse { on: true },
                    Effect::SetClickThrough { on: false },
                ]
            }
            Event::DragDelta { dx, dy } => {
                if !self.dragging {
                    return vec![];
                }
                // 先饱和再加，越界的增量交给 clamped 夹，不在加法上溢出。
                self.pos = self.clamped(Point::new(
                    self.pos.x.saturating_add(dx),
                    self.pos.y.saturating_add(dy),
                ));
                vec![Effect::MoveWindow { pos: self.pos }]
            }
            Event::DragEnd => {
                // 没在拖动就什么都不发，与 DragDelta 一致。运行时逢左键松开必发 DragEnd，
                // 不保证之前有 DragStart。
                if !self.dragging {
                    return vec![];
                }
                // 不同步穿透：此刻手里的光标信息可能是拖动途中的旧值，
                // 下一次轮询带着新位置来时会重新同步，最多晚一个轮询间隔。
                self.dragging = false;
                let scale = self.scale.max(0.5);
                let floor = crate::behavior::floor_y(&self.area(), &self.rect());
                let drop = (DROP_OFFSET_Y * scale).round() as i32;
                let target_y = self.pos.y.saturating_add(drop).min(floor);
                if target_y > self.pos.y + 2 {
                    // 松手后只在落点下方轻微坠落一小段，触地瞬间压扁缓冲并显现临时地面，不掉到屏幕最底。
                    self.fall_target_y = Some(target_y);
                    self.fall_vy = (self.win_vel[1] * scale).clamp(0.0, 650.0 * scale);
                } else {
                    self.fall_target_y = None;
                    self.fall_vy = 0.0;
                    self.landing_fx_ms = Some(0);
                    self.landing_impact = 0.45;
                    self.rig_blender.apply_impulse(0.0, 180.0, 0.0);
                }
                vec![Effect::CaptureMouse { on: false }]
            }
            Event::Layout {
                size,
                work,
                areas,
                head_offset,
                scale,
            } => {
                self.scale = if scale.is_finite() && scale > 0.0 {
                    scale
                } else {
                    1.0
                };
                self.size = Point::new(size.x.max(1), size.y.max(1));
                self.work = work;
                self.areas = if areas.is_empty() { vec![work] } else { areas };
                self.head_offset = head_offset;
                self.pos = self.clamped(self.pos);
                self.prev_pos = self.pos;
                self.win_vel = [0.0, 0.0];
                self.fall_target_y = None;
                self.fall_vy = 0.0;
                self.move_nest_with_the_window();
                let area = self.area();
                let size = self.size;
                if let Some(ob) = &mut self.onboard {
                    ob.on_layout(area, size);
                }
                vec![Effect::MoveWindow { pos: self.pos }]
            }
            Event::MenuRequest => vec![Effect::ShowMenu],
            Event::Mouse { pos, kind, now } => {
                match kind {
                    MouseKind::Move => {
                        self.perception.cursor_moved(pos, now);
                        self.perception.input_pulse(0.012);
                    }
                    MouseKind::Click => self.perception.input_pulse(0.3),
                    MouseKind::Wheel => self.perception.input_pulse(0.05),
                }
                vec![]
            }
            Event::Key => {
                self.perception.input_pulse(0.08);
                vec![]
            }
            Event::Focus {
                exe,
                title,
                category,
                rect,
                now,
                ..
            } => {
                self.perception.focus_changed(
                    &AppInfo {
                        name: exe,
                        category,
                    },
                    &title,
                    now,
                    &mut self.signals,
                );
                self.perception.set_focus_rect(rect);
                vec![]
            }
            Event::Observe {
                now,
                mono,
                idle_ms,
                offset_secs,
            } => {
                self.last_now = Some(now);
                let dt = self
                    .last_observe
                    .map(|last| mono.0.saturating_sub(last.0))
                    .unwrap_or(0)
                    .min(5000);
                self.last_observe = Some(mono);
                self.cover.tick(mono);
                self.sync_password_cover(mono);
                self.perception.tick(mono, now, idle_ms, &mut self.signals);
                if self.onboard.is_some() {
                    self.seen = self.signals.len();
                    return self.usage_effects();
                }
                // 睡觉时按睡觉的速率演化数值。
                let body = if self.behavior.current == Behavior::Sleep {
                    BodyState::Sleeping
                } else {
                    BodyState::Awake
                };
                self.stats.advance(body, dt);
                let mut effects = self.usage_effects();
                let rect = self.rect();
                self.move_nest_with_the_window();
                // 这里逐字段借用：上下文借着感知与工作区的同时，还要改行为层与心思。
                let ctx = BehaviorContext {
                    perception: &self.perception,
                    needs: self.stats.needs(),
                    window: rect,
                    work: self.area(),
                    scale: self.scale,
                    peers: &self.peers,
                };
                let prev_behavior = self.behavior.current;
                // 被拖着或输密码捂眼时行为层不推进：不挪窗口、不掏键盘、不打扰。
                if !self.dragging
                    && !self.cover.is_active()
                    && let Some(pos) = self.behavior.tick(mono, dt, &ctx)
                {
                    let pos = clamp_point(pos, &self.area(), &rect);
                    if pos != self.pos {
                        self.pos = pos;
                        effects.push(Effect::MoveWindow { pos });
                    }
                }
                if self.behavior.current == Behavior::Nuzzle && prev_behavior != Behavior::Nuzzle {
                    self.stats.apply(Action::Pet);
                }
                if self.behavior.has_heading() {
                    self.anim.face(self.behavior.facing_left);
                } else {
                    self.behavior.facing_left = self.anim.facing_left();
                }
                // 捂眼期间保持安静，不发提醒也不打断。
                if !self.cover.is_active() {
                    // 心思看一遍这一拍攒下的信号与时间，要说话就把猫叫醒。只给它没看过的那一段：
                    // 没人取信号时连来两拍现状事件，同一个信号不会被回答两遍。
                    let (day, local) = local_parts(now, offset_secs);
                    let mind_ctx = MindContext {
                        now,
                        day,
                        local,
                        presence: self.perception.presence,
                        needs: self.stats.needs(),
                    };
                    if let Some(say) = self.mind.observe(&mind_ctx, &self.signals[self.seen..]) {
                        self.behavior.wake(mono, &ctx);
                        if let Some(action) = say.with {
                            self.stats.apply(action);
                            if action == Action::Stretch {
                                self.behavior.perform(
                                    crate::behavior::Behavior::Stretch,
                                    mono,
                                    &ctx,
                                );
                            }
                        }
                        // 手动提醒的文字是主人写的，先照说。别的话内核不带，运行时拿着意图去问 mod 的 speech 钩子，
                        // 配了大模型时再由大模型接话。
                        if !say.text.is_empty() {
                            self.say(say.text.clone(), mono, say.ms);
                        }
                        effects.push(Effect::Speak {
                            text: say.text,
                            ms: say.ms,
                            reason: say.reason,
                        });
                    }
                }
                self.sync_external_gaze();
                self.seen = self.signals.len();
                effects
            }
            Event::Lifecycle { what, now } => {
                self.perception.lifecycle(what, now, &mut self.signals);
                if let Some(ob) = &mut self.onboard {
                    match what {
                        Lifecycle::Lock | Lifecycle::RemoteDisconnect | Lifecycle::Suspend => {
                            ob.set_paused(true, self.last_tick);
                        }
                        Lifecycle::Unlock | Lifecycle::RemoteConnect | Lifecycle::Resume => {
                            ob.set_paused(false, self.last_tick);
                        }
                        Lifecycle::Boot => {}
                    }
                }
                self.usage_effects()
            }
            Event::Windows(list) => {
                self.perception.snapshot_windows(list);
                vec![]
            }
            Event::Action(action) => {
                if self.onboard.is_none() {
                    self.stats.apply(action);
                }
                vec![]
            }
            Event::InputAvailable(available) => {
                self.perception.input_available = available;
                vec![]
            }
            Event::PasswordFocus { focused, now } => {
                self.perception.password_focus = focused;
                let sleeping = self.behavior.current == Behavior::Sleep;
                if self.cover.set_password_focus(focused, sleeping, now) {
                    self.behavior.stop_for_privacy(now);
                    self.sync_external_gaze();
                }
                vec![]
            }
            Event::Menu { item, now } => {
                if item == MENU_DEBUG {
                    return vec![Effect::ShowDebug];
                }
                if item == MENU_REPLAY_ONBOARD {
                    if self.onboard.as_ref().is_some_and(|ob| !ob.is_replay()) {
                        return vec![];
                    }
                    return vec![Effect::ReplayOnboard];
                }
                if item == MENU_SETTINGS {
                    return vec![Effect::ShowSettings];
                }
                if item == MENU_QUIT {
                    return self.quit("menu");
                }
                if self.onboard.is_some() {
                    return vec![];
                }
                // 被摸被喂的时候猫可能在睡，先叫醒再说。
                if let Some(action) = MENU_ACTIONS.get(item).copied() {
                    // 用事件带来的时刻。菜单可能开了好一会儿，拿上一拍的时刻当现在，
                    // 气泡的截止时刻会落在菜单打开之前，那句话一帧都显示不出来。
                    let mono = now;
                    let ctx = BehaviorContext {
                        perception: &self.perception,
                        needs: self.stats.needs(),
                        window: self.rect(),
                        work: self.area(),
                        scale: self.scale,
                        peers: &self.peers,
                    };
                    self.behavior.wake(mono, &ctx);
                    let effect = self.react(action);
                    return vec![effect];
                }
                vec![]
            }
            Event::Perform {
                behavior,
                now: mono,
            } => {
                if self.cover.is_active() || self.onboard.is_some() {
                    return vec![];
                }
                // 只放行短动作，不许从外面把猫塞进睡觉或追逐。
                let ctx = BehaviorContext {
                    perception: &self.perception,
                    needs: self.stats.needs(),
                    window: self.rect(),
                    work: self.area(),
                    scale: self.scale,
                    peers: &self.peers,
                };
                self.behavior.perform(behavior, mono, &ctx);
                vec![]
            }
            Event::Peers(list) => {
                self.peers = list;
                vec![]
            }
            Event::Reminders(list) => {
                self.mind.set_reminders(list);
                vec![]
            }
            Event::CatchUp { elapsed_ms } => {
                // 不在的这段时间猫在睡觉，最多补八小时。
                let slept_ms = elapsed_ms.min(8 * 3_600_000);
                self.stats.advance(BodyState::Sleeping, slept_ms);
                self.mind.back_from_sleep(slept_ms);
                vec![]
            }
            Event::OnboardStart {
                act,
                replay,
                name,
                now,
            } => {
                self.dragging = false;
                let area = self.area();
                let size = self.size;
                let (st, pos) = OnboardState::new(act, replay, name, area, size, now);
                self.pos = self.clamped(pos);
                self.prev_pos = self.pos;
                self.win_vel = [0.0, 0.0];
                self.fall_target_y = None;
                self.fall_vy = 0.0;
                self.onboard = Some(st);
                self.smoothed_pose = None;
                self.rig_blender.reset();
                self.current_rig = None;
                vec![Effect::MoveWindow { pos: self.pos }]
            }
            Event::OnboardInput { input } => {
                let cursor = self.cursor.or(self.perception.cursor);
                let area = self.area();
                let size = self.size;
                let step = self
                    .onboard
                    .as_mut()
                    .map(|ob| ob.handle_input(input, cursor, area, size))
                    .unwrap_or_default();
                self.apply_onboard_step(step)
            }
            Event::Quit { reason } => self.quit(&reason),
        }
    }

    fn apply_onboard_step(&mut self, step: OnboardStep) -> Vec<Effect> {
        let mut effects = Vec::new();
        if let Some(pos) = step.move_to {
            let pos = self.clamped(pos);
            if pos != self.pos {
                self.pos = pos;
                effects.push(Effect::MoveWindow { pos });
            }
        }
        if let Some(name) = step.save_name {
            effects.push(Effect::OnboardSaveName { name });
        }
        if step.save_llm {
            effects.push(Effect::OnboardSaveLlm);
        }
        if let Some(flags) = step.progress {
            effects.push(Effect::OnboardProgress(flags));
        }
        if step.finished
            && let Some(ob) = self.onboard.take()
        {
            if !ob.is_replay() {
                self.behavior.nest = self.clamped(ob.nest());
            }
            self.smoothed_pose = None;
            self.rig_blender.reset();
            self.current_rig = None;
        }
        effects
    }

    /// 定稿的焦点时段变成持久化效果。写不写盘由运行时决定。
    fn usage_effects(&mut self) -> Vec<Effect> {
        self.perception
            .take_closed_spans()
            .into_iter()
            .map(Effect::RecordUsage)
            .collect()
    }

    fn quit(&mut self, reason: &str) -> Vec<Effect> {
        self.quit = true;
        // 还在进行的那一段也落定，否则最后一次切换窗口之后的时间整段丢失。
        let mut effects = Vec::new();
        if let Some(now) = self.last_now {
            self.perception.interrupt(now);
            effects.extend(self.usage_effects());
        }
        effects.extend([
            Effect::Log {
                level: LogLevel::Info,
                target: "world".into(),
                message: format!("quit: {reason}"),
            },
            Effect::Quit { code: 0 },
        ]);
        effects
    }

    /// 朝向只有一个事实源：发呆与盯着鼠标时是动画层跟着光标转出来的方向，行为层拿它算头的位置；
    /// 其余行为是行为层自己的方向，动画层跟着对齐，猫才不会睡着或敲着键盘翻身。
    fn sync_facing(&mut self) {
        if self.behavior.has_heading() {
            self.anim.face(self.behavior.facing_left);
        } else {
            self.behavior.facing_left = self.anim.facing_left();
        }
    }

    /// 睡着时密码框聚焦不叫醒猫；若密码框一直没失焦而猫后来醒了，立刻补上捂眼。
    fn sync_password_cover(&mut self, now: MonoMs) {
        if self.perception.password_focus
            && self.behavior.current != Behavior::Sleep
            && !self.cover.is_covering()
            && self.cover.set_password_focus(true, false, now)
        {
            self.behavior.stop_for_privacy(now);
        }
    }

    fn sync_external_gaze(&mut self) {
        let target = self
            .explicit_look
            .or_else(|| self.behavior.peer_gaze_target());
        if self.gaze.external() != target {
            self.gaze.set_external(target);
        }
    }

    fn tick(&mut self, now: MonoMs) -> Vec<Effect> {
        self.last_tick = now;
        let mut onboard_effects = Vec::new();
        if self.onboard.is_some() {
            let cursor = self.cursor.or(self.perception.cursor);
            let area = self.area();
            let size = self.size;
            let scale = self.scale;
            let step = self
                .onboard
                .as_mut()
                .map(|ob| ob.tick(now, cursor, area, size, scale))
                .unwrap_or_default();
            onboard_effects = self.apply_onboard_step(step);
        }
        self.cover.tick(now);
        self.sync_password_cover(now);
        self.sync_external_gaze();
        self.anim.advance(now);
        let gaze = self.gaze.tick(GazeInput {
            now,
            anchor: self.head_center(),
            cursor: self.cursor.or(self.perception.cursor),
            cursor_speed: self.perception.cursor_speed,
            active_window: self.perception.focus_rect,
            presence: self.perception.presence,
            behavior: self.behavior.current,
            input_available: self.perception.input_available,
            covering_eyes: self.cover.is_covering(),
        });
        self.anim.set_gaze(gaze);
        let dt_ms = self
            .smoothed_pose
            .and_then(|(prev_t, _)| (now.0 >= prev_t.0).then_some((now.0 - prev_t.0) as f32))
            .unwrap_or(0.0);
        let mut fall_move: Option<Point> = None;
        if let Some(target_y) = self.fall_target_y
            && dt_ms > 0.0
        {
            let dt = (dt_ms / 1000.0).min(0.05);
            let scale = self.scale.max(0.5);
            let g = 2100.0 * scale;
            self.fall_vy = (self.fall_vy + g * dt).min(1200.0 * scale);
            let floor = crate::behavior::floor_y(&self.area(), &self.rect());
            let land_y = target_y.min(floor);
            let next_y = (self.pos.y as f32 + self.fall_vy * dt).round() as i32;
            if next_y >= land_y {
                self.pos.y = land_y;
                self.fall_target_y = None;
                let impact = (self.fall_vy / (580.0 * scale)).clamp(0.45, 1.0);
                self.fall_vy = 0.0;
                self.landing_fx_ms = Some(0);
                self.landing_impact = impact;
                self.rig_blender
                    .apply_impulse(0.0, 170.0 + 240.0 * impact, 0.0);
                fall_move = Some(self.pos);
            } else if next_y != self.pos.y {
                self.pos.y = next_y;
                fall_move = Some(self.pos);
            }
        } else if let Some(ms) = self.landing_fx_ms
            && dt_ms > 0.0
        {
            let next = ms.saturating_add(dt_ms.round() as u64);
            if next >= 950 {
                self.landing_fx_ms = None;
            } else {
                self.landing_fx_ms = Some(next);
            }
        }
        let target = self.raw_pose(now).sanitized();
        let mut smoothed = match self.smoothed_pose {
            Some((prev_t, prev))
                if prev.mode == target.mode
                    && prev.flip == target.flip
                    && now.0 >= prev_t.0
                    && now.0.saturating_sub(prev_t.0) < POSE_SNAP_GAP_MS =>
            {
                smooth_pose(prev, target, dt_ms)
            }
            _ => target,
        };
        if self.cover.is_covering() {
            smoothed.gaze_x = 0.0;
            smoothed.gaze_y = 0.0;
        }
        self.smoothed_pose = Some((now, smoothed));
        let world_accel = if dt_ms > 0.5 && dt_ms < POSE_SNAP_GAP_MS as f32 {
            let dt = (dt_ms / 1000.0).max(0.004);
            let scale = self.scale.max(0.25);
            let inst_vx = (self.pos.x - self.prev_pos.x) as f32 / scale / dt;
            let inst_vy = (self.pos.y - self.prev_pos.y) as f32 / scale / dt;
            let ax = ((inst_vx - self.win_vel[0]) / dt).clamp(-2600.0, 2600.0);
            let ay = ((inst_vy - self.win_vel[1]) / dt).clamp(-2600.0, 2600.0);
            let vel_alpha = 1.0 - (-dt * 18.0).exp();
            self.win_vel[0] += (inst_vx - self.win_vel[0]) * vel_alpha;
            self.win_vel[1] += (inst_vy - self.win_vel[1]) * vel_alpha;
            // 拖拽悬空时惯性甩动更明显，平时走动时保持轻柔跟风。
            let gain = if self.dragging { 0.85 } else { 0.25 };
            [ax * gain, ay * gain]
        } else {
            self.win_vel = [0.0, 0.0];
            [0.0, 0.0]
        };
        self.prev_pos = self.pos;
        let mut rig_target = crate::rig::RigPose::from_pose(&target);
        if self.cover.is_covering() {
            rig_target.gaze_x = 0.0;
            rig_target.gaze_y = 0.0;
        }
        let blended_rig = self
            .rig_blender
            .step_with_forces(rig_target, dt_ms, world_accel);
        self.current_rig = Some((now, blended_rig));
        let mut effects = onboard_effects;
        if let Some(pos) = fall_move {
            effects.push(Effect::MoveWindow { pos });
        }
        effects.extend(self.sync_click_through());
        effects.push(Effect::Present);
        effects
    }

    /// 点击穿透只在“已知光标压在透明处且没在拖动”时打开。光标位置未知时保持可点，
    /// 免得启动瞬间猫点不动。状态没变就不发效果。
    fn sync_click_through(&mut self) -> Vec<Effect> {
        let want = self.cursor.is_some() && !self.dragging && !self.on_body;
        if want == self.click_through {
            vec![]
        } else {
            self.click_through = want;
            vec![Effect::SetClickThrough { on: want }]
        }
    }

    fn cursor_near(&self) -> bool {
        self.cursor
            .is_some_and(|c| self.rect().inflated(NEAR_MARGIN).contains(c))
    }

    /// 窗口整个留在它所在的那块屏里。屏比窗口还小时贴左上角。
    /// 按并集夹的话，从高屏拖到矮屏时窗口可以停在矮屏下沿外面，整只猫不见了。
    fn clamped(&self, pos: Point) -> Point {
        let rect = Rect::new(pos.x, pos.y, self.size.x, self.size.y);
        let area = pick_area(&self.areas, rect).unwrap_or(self.work);
        clamp_point(pos, &area, &rect)
    }

    /// 窗口换了屏就把窝搬过去。窝留在别的屏上，回窝只是走到这块屏的边上，睡在屏缝里。
    fn move_nest_with_the_window(&mut self) {
        let area = self.area();
        if area == self.home_area {
            return;
        }
        self.home_area = area;
        if !area.contains(self.behavior.nest) {
            self.behavior.nest = home_nest(&area, &self.rect());
        }
    }
}

/// 挑窗口该算在哪块屏上：中心落在哪块就用哪块。
/// 落在屏与屏之间的缝里时，先看横坐标落在哪块屏的范围内，再看纵坐标。各屏高度不同时，
/// 从高屏往矮屏拖，窗口会先停在矮屏下沿以外，按横坐标认屏，猫才会被夹上矮屏而不是贴在高屏边上不动。
/// 都不落时取与窗口重叠面积最大的那块。
fn pick_area(areas: &[Rect], window: Rect) -> Option<Rect> {
    let center = window.center();
    areas
        .iter()
        .copied()
        .find(|area| area.contains(center))
        .or_else(|| {
            areas
                .iter()
                .copied()
                .find(|area| center.x >= area.x && center.x < area.right())
        })
        .or_else(|| {
            areas
                .iter()
                .copied()
                .find(|area| center.y >= area.y && center.y < area.bottom())
        })
        .or_else(|| {
            areas
                .iter()
                .copied()
                .max_by_key(|area| overlap(*area, window))
        })
}

/// 两个矩形的重叠面积，不相交是 0。
fn overlap(a: Rect, b: Rect) -> i64 {
    let w = i64::from(a.right().min(b.right()) - a.x.max(b.x));
    let h = i64::from(a.bottom().min(b.bottom()) - a.y.max(b.y));
    if w > 0 && h > 0 { w * h } else { 0 }
}

/// 帧率无关的指数平滑：把连续姿态参数向目标拉近，同时保留离散状态、眨眼、腮红与捂眼曲线精确不变。
fn smooth_pose(
    prev: crate::pose::Pose,
    target: crate::pose::Pose,
    dt_ms: f32,
) -> crate::pose::Pose {
    let alpha = 1.0 - (-dt_ms / POSE_SMOOTH_TAU_MS).exp();
    let gaze_alpha = 1.0 - (-dt_ms / GAZE_SMOOTH_TAU_MS).exp();
    let lerp = |a: f32, b: f32, k: f32| a + (b - a) * k;
    let mut out = target;
    out.body_dx = lerp(prev.body_dx, target.body_dx, alpha);
    out.body_dy = lerp(prev.body_dy, target.body_dy, alpha);
    out.body_squash = lerp(prev.body_squash, target.body_squash, alpha);
    out.head_dx = lerp(prev.head_dx, target.head_dx, alpha);
    out.head_dy = lerp(prev.head_dy, target.head_dy, alpha);
    out.head_tilt = lerp(prev.head_tilt, target.head_tilt, alpha);
    out.ear_l = lerp(prev.ear_l, target.ear_l, alpha);
    out.ear_r = lerp(prev.ear_r, target.ear_r, alpha);
    out.gaze_x = lerp(prev.gaze_x, target.gaze_x, gaze_alpha);
    out.gaze_y = lerp(prev.gaze_y, target.gaze_y, gaze_alpha);
    out.tail_lift = lerp(prev.tail_lift, target.tail_lift, alpha);
    out.tail_wag = lerp(prev.tail_wag, target.tail_wag, alpha);
    for i in 0..4 {
        out.leg_dx[i] = lerp(prev.leg_dx[i], target.leg_dx[i], alpha);
        out.leg_lift[i] = lerp(prev.leg_lift[i], target.leg_lift[i], alpha);
    }
    for i in 0..2 {
        out.paw_lift[i] = lerp(prev.paw_lift[i], target.paw_lift[i], alpha);
    }
    out.sanitized()
}

/// 把一句话修进气泡：超过 [`MAX_SPEECH_CHARS`] 的截掉，留个省略号。按字数算，不按字节。
/// 运行时比较大模型的话与规则版的那句是不是同一句时也用它，比的是屏幕上看得到的那一句。
pub fn fit_speech(text: &str) -> String {
    let mut chars = text.chars();
    let short: String = chars.by_ref().take(MAX_SPEECH_CHARS + 1).collect();
    if chars.next().is_some() || short.chars().count() > MAX_SPEECH_CHARS {
        let mut kept: String = short.chars().take(MAX_SPEECH_CHARS - 1).collect();
        kept.push('…');
        kept
    } else {
        short
    }
}

#[cfg(test)]
mod tests;
