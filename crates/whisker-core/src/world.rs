//! World：内核状态机。收 Event 出 Effect，单线程，不碰 OS。
//! 管窗口不跑出工作区、透明处点击穿透、拖动、呼吸眨眼与看向光标；
//! R2 起还养着一个感知状态机，把传感器事件攒成“现在是什么情况”；
//! R3 起由 `Observe` 推进数值与心思，并由 `Observe`/`Tick` 共享的单调水位入口推进动作与微动作层。
//! 子模块导航：构造与事件入口 `ctor`、事件分发 `events`、只读查询与存档发言接口 `query`、生物共振 Phase 1 引擎接线 `bio_engine`、生物共振 Phase 2 信任习惯与昼夜作息接线 `bio_phase2`、离线追赶与在线自主生活兜底 `bio_lifecycle`、调试覆写与诊断 `debug`、运行时表情混合 `expression`、辅助步进与裁剪 `helpers`、心情性格互动大脑与自然鼠标逗猫 `engagement`、智能涌现导演 `emergence`、激光红点逗猫 `laser`、钻纸箱躲猫猫 `peek_box`、零食交互投喂 `treat`、可拨动毛线球 `yarn_ball`、摸头呼噜与敏感区 `petting`、微天气状态机 `weather`、晒太阳与猫抓板解压 `sunbath_scratch`、踩踩肉垫印 `pawprints`、桌面猫窝小基地 `nest`、多猫同屏小剧场 `peer_skit`、每日猫步计步器 `pedometer`、快捷倒计时 `quick_timer`、休息提醒微特效 `rest_cue`、定时收尾仪式 `wind_down`、收尾仪式视觉快照 `wind_down_visual`、趣味闲置微剧场 `idle_theater`、照顾仪式感信号 `ritual_cue`、纪念日轻庆祝信号 `celebration_cue`、四情绪伴随微光信号 `mood_spark_cue`、晨间问候微光信号 `morning_cue`、桌面小水碗与喝水打卡 `water_bowl`、桌面专注呼吸引导 `breathing`、桌面小花盆微养成 `plant`、运行期里程碑快照 `milestones`、专注里程碑彩蛋引擎 `milestone_easter_egg`、氛围情绪粒子推导 `ambient_mood`、纪念日与久坐深夜关怀 `care_nudge`、番茄钟陪伴模式 `pomodoro`、帧率与姿态合成 `pose`、窗口地形与布局复位 `terrain`、窗顶支撑跟踪与失撑恢复 `support`、单拍推进 `tick`。

use crate::{
    anim::Anim,
    apps::AppInfo,
    behavior::{
        Behavior, BehaviorState, Context as BehaviorContext, FLAVOR_SPEECH_MS, FrameRateTier,
        LandingEvent, SpeechCue, care_reaction, clamp_point, home_nest,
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

mod ambient_mood;
mod bio_engine;
mod bio_lifecycle;
mod bio_phase2;
mod breathing;
mod care_nudge;
mod celebration_cue;
mod ctor;
mod debug;
mod emergence;
mod engagement;
mod events;
mod expression;
mod helpers;
mod idle_theater;
mod laser;
mod milestone_easter_egg;
mod milestones;
mod mood_spark_cue;
mod morning_cue;
mod nest;
mod pawprints;
mod pedometer;
mod peek_box;
mod peer_skit;
mod petting;
mod plant;
mod pomodoro;
mod pose;
mod query;
mod quick_timer;
mod rest_cue;
mod ritual_cue;
mod sunbath_scratch;
mod support;
mod terrain;
mod tick;
mod treat;
mod water_bowl;
mod weather;
mod wind_down;
mod wind_down_visual;
mod yarn_ball;
pub use ambient_mood::{AmbientMoodKind, AmbientMoodState};
pub use bio_lifecycle::{
    AUTO_DRINK_HEALTH_DELTA, AUTO_DRINK_IDLE_MS, AUTO_DRINK_THIRST_DELTA,
    AUTO_DRINK_THIRST_THRESHOLD, AUTO_EAT_HUNGER_DELTA, AUTO_EAT_HUNGER_THRESHOLD,
    AUTO_EAT_IDLE_MS, CATCH_UP_MAX_BODY_DRIFT, CATCH_UP_MAX_MS, CATCH_UP_TIER1_MAX_MS,
    CATCH_UP_TIER2_MAX_MS, CATCH_UP_TIER3_MAX_MS, CatchUpTier,
};
pub use breathing::{
    BREATHING_CYCLE_MS, BREATHING_DEFAULT_CYCLES, BREATHING_PHASE_MS, BreathingPhase,
    BreathingSnapshot,
};
pub use care_nudge::{
    ADOPTION_FIRST_YEAR_DAYS, ADOPTION_FULL_MONTH_DAYS, ALL_NIGHTER_END_HOUR,
    ALL_NIGHTER_END_MINUTE, ALL_NIGHTER_START_HOUR, CARE_ALL_NIGHTER_COOLDOWN_MS,
    CARE_ALL_NIGHTER_MAX_PER_NIGHT, CARE_BEDTIME_COOLDOWN_MS, CARE_BEDTIME_MAX_PER_NIGHT,
    CARE_LATE_NIGHT_ACTIVE_MINS, CARE_NUDGE_COOLDOWN_MS, CARE_SEDENTARY_THRESHOLD_MINS, CareNudge,
    CareNudgeEngine, CareNudgeInput, CareNudgeKind, CareQuietGates, CareTone, DEFAULT_BEDTIME_HOUR,
    DEFAULT_BEDTIME_MINUTE, HolidayKind, NightOwlConfig, NightOwlTier, classify_night_owl,
    is_late_night, night_owl_message,
};
pub use celebration_cue::{
    CELEBRATION_CUE_DURATION_MS, CELEBRATION_FADE_IN_MS, CELEBRATION_FADE_OUT_MS,
    CelebrationCueSnapshot, CelebrationCueState,
};
pub use debug::{DebugOverrides, DebugPatch, MAX_DEBUG_JUMP_HOPS, TerrainDebugSummary};
pub use emergence::{
    EMERGENCE_COOLDOWN_MAX_MS, EMERGENCE_COOLDOWN_MIN_MS, EMERGENCE_EVAL_INTERVAL_MS,
    EMERGENCE_KEY_BURST_THRESHOLD, EMERGENCE_KEY_WINDOW_MS, EmergenceKind,
};
pub use engagement::{
    EngagementSnapshot, HAND_PLAY_COOLDOWN_MS, HAND_PLAY_IDLE_FALLBACK_MS, HAND_PLAY_MAX_DIST_PX,
    HAND_PLAY_MIN_DIST_PX, HAND_PLAY_MIN_REVERSALS, HAND_PLAY_MIN_TRAVEL_PX, HandPlayReaction,
};
pub use helpers::fit_speech;
use helpers::{pick_area, pick_area_idx};
pub use idle_theater::{
    IDLE_THEATER_BUG_COOLDOWN_MS, IDLE_THEATER_BUG_DURATION_MS, IDLE_THEATER_BUG_IDLE_TRIGGER_MS,
    IDLE_THEATER_SLEEP_PERIOD_MS, WorldIdleTheater, WorldIdleTheaterKind,
};
pub use laser::{
    LASER_COOLDOWN_MS, LASER_DUST_MS, LASER_MAX_DURATION_MS, LASER_MAX_POUNCES, LASER_STALK_MIN_MS,
    LASER_STALK_NEAR_PX, LASER_STALK_STILL_TRIGGER_MS, LASER_TRAIL_MAX, LASER_WIGGLE_MS,
    LaserDustFx, LaserPhase, LaserTrailPoint, LaserVisualState,
};
pub use milestone_easter_egg::{
    MILESTONE_EGG_FOCUS_THRESHOLD, MILESTONE_EGG_HYDRATION_THRESHOLD,
    MILESTONE_EGG_PEDOMETER_THRESHOLD, MILESTONE_EGG_PLANT_THRESHOLD, MILESTONE_EGG_TODO_THRESHOLD,
    MilestoneEggSnapshot, MilestoneEggTier, MilestoneMicroAction,
};
pub use milestones::{MilestoneSnapshot, TODO_CLEAR_SPEAK_TEXT};
pub use mood_spark_cue::{
    MOOD_SPARK_CUE_DURATION_MS, MOOD_SPARK_FADE_IN_MS, MOOD_SPARK_FADE_OUT_MS, MoodSparkCueKind,
    MoodSparkCueSnapshot, MoodSparkCueState,
};
pub use morning_cue::{
    MORNING_CUE_DURATION_MS, MORNING_CUE_FADE_IN_MS, MORNING_CUE_FADE_OUT_MS, MorningCueKind,
    MorningCueSnapshot, MorningCueState,
};
pub use nest::{
    NEST_ARRIVE_TOLERANCE_PX, NEST_AUTO_IDLE_MS, NEST_COZY_RAMP_MS, NEST_RECOVERY_INTERVAL_MS,
    NestStatus,
};
pub use pawprints::{PAWPRINTS_AUTO_COOLDOWN_MS, PAWPRINTS_DURATION_MS, PawprintsVisualState};
pub use pedometer::{PEDOMETER_MAX_STEP_DX_PX, PEDOMETER_PX_PER_STEP, PedometerSnapshot};
pub use peek_box::{
    PEEK_BOX_AUTO_COOLDOWN_MS, PEEK_BOX_AUTO_IDLE_MIN_MS, PEEK_BOX_HIDE_MAX_MS,
    PEEK_BOX_HIDE_MIN_MS, PEEK_BOX_POP_MS, PEEK_BOX_SWAT_COOLDOWN_MS, PEEK_BOX_SWAT_MS,
    PEEK_BOX_SWAT_RANGE_PX, PeekBoxStatus,
};
pub use peer_skit::{
    PEER_SKIT_AUTO_IDLE_MS, PEER_SKIT_COOLDOWN_MS, PEER_SKIT_DURATION_MS, PEER_SKIT_MAX_DIST_PX,
    PeerSkitStatus,
};
pub use petting::{
    PET_PURR_ACTIVE_THRESHOLD, PET_PURR_MIN_DIST_PX, PET_PURR_REWARD_INTERVAL_MS,
    PET_PURR_SOUND_INTERVAL_MS, PET_PURR_START_MS, PET_SENSITIVE_COOLDOWN_MS,
    PET_SENSITIVE_DIST_PX, PET_SENSITIVE_TRIGGER_MS, PetZone, PettingStatus, classify_pet_zone,
};
pub use plant::{PLANT_SWAY_PERIOD_MS, PLANT_WATERED_PULSE_MS, PlantSnapshot, PlantStage};
pub use quick_timer::{
    QUICK_TIMER_DEFAULT_LABEL, QUICK_TIMER_MAX_LABEL_CHARS, QUICK_TIMER_MAX_MINUTES,
    QUICK_TIMER_MIN_MINUTES, QuickTimerStatus,
};
pub use rest_cue::{
    REST_CUE_DURATION_MS, REST_CUE_FADE_IN_MS, REST_CUE_FADE_OUT_MS, RestCueKind, RestCueSnapshot,
    RestCueState,
};
pub use ritual_cue::{
    RITUAL_BATH_SHAKE_MS, RITUAL_CRAVING_COOLDOWN_MS, RITUAL_CRAVING_HUNGER_THRESHOLD,
    RITUAL_CRAVING_IDLE_TRIGGER_MS, RITUAL_CRAVING_PEEK_MS, RITUAL_TOWEL_RUB_MS, RitualCueKind,
    RitualCueSnapshot,
};
pub use sunbath_scratch::{
    EnvActKind, EnvActStatus, SCRATCH_COOLDOWN_MS, SCRATCH_DURATION_MS, SCRATCH_KEY_THRESHOLD,
    SCRATCH_KEY_WINDOW_MS, SUNBATH_AFTERNOON_END_HOUR, SUNBATH_AFTERNOON_START_HOUR,
    SUNBATH_AUTO_COOLDOWN_MS, SUNBATH_AUTO_IDLE_MS, SUNBATH_DURATION_MS, SUNBATH_FADE_IN_MS,
};
pub use treat::{
    TREAT_AFTERGLOW_MS, TREAT_FISH_DURATION_MS, TREAT_MUNCH_INTERVAL_MS, TREAT_TUBE_DURATION_MS,
    TreatStatus,
};
pub use water_bowl::{
    PropAnchorsSnapshot, WATER_BOWL_APPROACH_MS, WATER_BOWL_LAP_MS, WATER_BOWL_PRAISE_MS,
    WATER_BOWL_STREAK_WINDOW_MS, WaterBowlPhase, WaterBowlSnapshot,
};
pub use weather::{WEATHER_FADE_IN_MS, WEATHER_REACTION_COOLDOWN_MS, WeatherVisualState};
pub use wind_down::{
    WIND_DOWN_DEFAULT_MS, WIND_DOWN_MAX_MS, WIND_DOWN_MIN_MS, WindDownKind, WindDownStatus,
};
pub use wind_down_visual::{
    WIND_DOWN_VISUAL_BREATH_MS, WindDownVisualMode, WindDownVisualSnapshot,
};
pub use yarn_ball::{
    YARN_BAT_COOLDOWN_MS, YARN_BAT_RANGE_PX, YARN_CURSOR_FLICK_RANGE_PX, YARN_DEFAULT_FLICK_VX,
    YARN_DEFAULT_SPAWN_VX, YARN_EDGE_RESTITUTION, YARN_FRICTION_PX_S2, YARN_IDLE_TIMEOUT_MS,
    YARN_LOCAL_MAX_X, YARN_LOCAL_MIN_X, YARN_MAX_BATS, YARN_MAX_DURATION_MS, YARN_MAX_SPEED_PX_S,
    YARN_RADIUS_PX, YARN_STOP_EPS_PX_S, YarnVisualState,
};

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
    /// 猫咪性别。
    pub sex: crate::stats::Sex,
    /// 代谢稳态（常规代谢 / 慵懒低耗稳态）。
    pub metabolic_state: crate::stats::MetabolicState,
    /// 先天口味偏置映射（`FoodId -> [0.85, 1.15]`）。
    pub taste_profile: crate::stats::TasteProfile,
    /// 长期信任值（`0.0..=100.0`，默认 `35.0`）。
    pub trust: f32,
    /// 历史最高信任峰值（离线衰减双保底基准）。
    pub peak_trust: f32,
    /// 5 类习得玩耍偏好倍率（`[0.60, 1.80]`）。
    pub play_habits: crate::stats::habits::PlayHabits,
    /// 主人作息昼夜偏移小时（`[-2.5, +2.5]`）。
    pub owner_peak_hour_offset: f32,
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
    /// 性别，由实例种子 50/50 确定性生成并随档案持久化。
    sex: crate::stats::Sex,
    /// 代谢稳态（默认 `Intact`，可随时切换并随档案持久化）。
    metabolic_state: crate::stats::MetabolicState,
    /// 先天口味偏置（`FoodId -> [0.85, 1.15]`），由实例种子稳定生成并随档案持久化。
    taste_profile: crate::stats::TasteProfile,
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
    /// 激光红点逗猫状态机（仅驻留内存，不写入 `Snapshot`）。
    laser: laser::LaserState,
    /// 「钻纸箱躲猫猫」三段互动状态机（仅驻留内存，不写入 `Snapshot`）。
    peek_box: peek_box::PeekBoxState,
    /// 小鱼干 / 猫条交互投喂状态机（仅驻留内存，不写入 `Snapshot`）。
    treat: treat::TreatState,
    /// 可拨动桌面毛线球物理状态机（仅驻留内存，不写入 `Snapshot`）。
    yarn: yarn_ball::YarnBallState,
    /// 「摸头呼噜」连抚节奏与敏感区状态机（仅驻留内存，不写入 `Snapshot`）。
    petting: petting::PettingState,
    /// 桌面微天气氛围状态机（仅驻留内存，不写入 `Snapshot`）。
    weather: weather::WeatherState,
    /// 「窗台晒太阳打盹」与「猫抓板解压」环境互动状态机（仅驻留内存，不写入 `Snapshot`）。
    env_act: sunbath_scratch::EnvActState,
    /// 纯内核运行期互动里程碑计数（仅驻留内存，不写入 `Snapshot`）。
    milestones: milestones::MilestoneCounters,
    /// 「踩踩肉垫印」轻互动状态机（仅驻留内存，不写入 `Snapshot`）。
    pawprints: pawprints::PawprintsState,
    /// 「桌面猫窝小基地」锚点与归巢状态机（仅驻留内存，不写入 `Snapshot`）。
    nest: nest::NestState,
    /// 多猫同屏轻量小剧场状态机（仅驻留内存，不写入 `Snapshot`）。
    peer_skit: peer_skit::PeerSkitState,
    /// 每日猫步计步器与窗顶跳跃里程碑状态（仅驻留内存，不写入 `Snapshot`）。
    pedometer: pedometer::PedometerState,
    /// 快捷喝水/歇眼倒计时状态机（仅驻留内存，不写入 `Snapshot`）。
    quick_timer: quick_timer::QuickTimerState,
    /// 「午间小憩 / 晚安仪式」定时收尾陪伴模式状态机（仅驻留内存，不写入 `Snapshot`）。
    wind_down: wind_down::WindDownState,
    /// 「趣味闲置微剧场」触发状态机（仅驻留内存，不写入 `Snapshot`）。
    idle_theater: idle_theater::IdleTheaterState,
    /// 「照顾仪式感与馋嘴轻量信号」状态机（仅驻留内存，不写入 `Snapshot`）。
    ritual_cue: ritual_cue::RitualCueState,
    /// 「桌面小水碗 / 一起喝水打卡」状态机（仅驻留内存，不写入 `Snapshot`）。
    water_bowl: water_bowl::WaterBowlState,
    /// 「桌面专注呼吸引导」4-4-4-4 方块呼吸状态机（仅驻留内存，不写入 `Snapshot`）。
    breathing: breathing::BreathingState,
    /// 「桌面小花盆 / 每日浇水小绿芽」五档微养成状态机（仅驻留内存，不写入 `Snapshot`）。
    plant: plant::PlantState,
    /// 「专注里程碑解锁猫咪专属小口头禅与彩蛋动作」引擎状态（仅驻留内存，不写入 `Snapshot`）。
    milestone_eggs: milestone_easter_egg::MilestoneEggState,
    /// 「心情 × 性格」自然鼠标逗猫概率状态机（仅驻留内存，不写入 `Snapshot`）。
    hand_play: engagement::HandPlayState,
    /// 「性格 × 心情」智能涌现导演状态机（仅驻留内存，不写入 `Snapshot`）。
    emergence: emergence::EmergenceState,
    /// 在线自主生活兜底单调时钟与触发统计（仅驻留内存，不写入 `Snapshot`）。
    self_care: bio_lifecycle::SelfCareState,
    /// 纯内存生物共振调参表（默认 5.0× 标准桌宠档，绝不落盘）。
    bio_tuning: crate::stats::BioTuning,
    /// L3 胃容积、待消化热量与零食犯腻状态（纯内存，不落盘）。
    stomach: crate::stats::StomachState,
    /// L1/L3 能量结余池与滑动 24h 非对称体脂上限守卫（纯内存）。
    metabolic: crate::stats::MetabolicTracker,
    /// 社交电量迟滞状态机（`<= 0.20` 过刺激疲劳，`>= 0.55` 解除；纯内存）。
    social_battery: crate::stats::SocialBattery,
    /// 长期信任与依恋边界状态机（`trust` / `peak_trust` 随 `Snapshot` 持久化）。
    trust: crate::stats::bonding::TrustState,
    /// 5 类习得玩耍偏好倍率（随 `Snapshot` 持久化）。
    play_habits: crate::stats::habits::PlayHabits,
    /// 主人作息昼夜偏移跟踪器（`owner_peak_hour_offset` 随 `Snapshot` 持久化）。
    circadian: crate::stats::circadian::CircadianTracker,
    /// Phase 2 纯内存运行期追踪状态（边界尊重计时、日常陪伴累计与最近墙钟）。
    bio_phase2: bio_phase2::BioPhase2Runtime,
    /// 上一次代谢步进已结算的计步器今日步数基准。
    metabolic_last_steps: u32,
    /// 累计因胃满或犯腻拒食次数。
    feed_refusal_count: u32,
    /// 累计零食饱腻递减或拒食触发次数。
    treat_satiation_events: u32,
    /// 累计社交电量进入过刺激疲劳态次数。
    social_fatigue_count: u32,
}

impl World {
    /// 由当前月龄、体脂量（`needs.weight`）与肌肉量（`needs.muscle`）派生体型视觉比例因子。
    /// 默认成年标准体型（`DEFAULT_AGE_MONTHS`、`DEFAULT_WEIGHT`、`DEFAULT_MUSCLE`）严格返回 `Physique::IDENTITY`。
    pub fn physique(&self) -> crate::rig::Physique {
        let needs = self.stats.needs();
        crate::rig::Physique::from_body(self.age_months, needs.weight, needs.muscle)
    }

    /// 导出面向「猫咪属性面板」与调试视图的公开只读属性快照（双层心情 + 状态条 + 体态 + 轻互动提示）。
    pub fn cat_attributes_snapshot(&self) -> crate::stats::CatAttributesSnapshot {
        let needs = self.stats.needs();
        crate::stats::CatAttributesSnapshot::from_state(&needs, self.affect, self.age_months)
    }
}

#[cfg(test)]
mod tests;
