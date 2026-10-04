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

mod events;
mod helpers;
mod pose;
pub use helpers::fit_speech;
use helpers::{pick_area, smooth_pose};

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
    /// 上一次真正执行 `tick` 的单调时刻，用于计算朝向停留步长（避免首次跳帧）。
    last_tick_at: Option<MonoMs>,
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
            last_tick_at: None,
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
                self.sync_facing();
                self.sync_click_through()
            }
            other => self.handle_other(other),
        }
    }

    fn tick(&mut self, now: MonoMs) -> Vec<Effect> {
        let facing_dt_ms = self
            .last_tick_at
            .map(|prev| now.0.saturating_sub(prev.0).min(250))
            .unwrap_or(0);
        self.last_tick = now;
        self.last_tick_at = Some(now);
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
        let can_face_cursor = self.perception.input_available
            && !self.dragging
            && self.fall_target_y.is_none()
            && !self.cover.is_active()
            && self.onboard.is_none()
            && !self.behavior.has_heading()
            && !self.behavior.is_grooming(now);
        if can_face_cursor && let Some(cursor) = self.cursor.or(self.perception.cursor) {
            let anchor = Point::new(self.pos.x + self.size.x / 2, self.head_center().y);
            self.anim
                .update_facing(cursor, anchor, self.scale, facing_dt_ms);
        } else {
            self.anim.pause_facing(facing_dt_ms);
        }
        self.sync_facing();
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
            rig_target.gaze_screen_x = 0.0;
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
}

#[cfg(test)]
mod tests;
