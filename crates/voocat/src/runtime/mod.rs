//! 实例运行时：主循环。窗口消息、控制通道、节拍翻成 Event 喂给内核，Effect 交给平台执行。
//! 与平台无关：窗口和控制通道都经 Platform trait 拿到，`--headless` 时连窗口都不要。
//! 子模块导航：启动引导 `init`、事件驱动 `driver`、感知 `sensors`、控制协议 `control`、状态 `status`、菜单 `menu`、大模型 `brain`/`context`、mod 接线 `mods`、同伴 `peers`、后台线程 `worker`、单轮收口 `helpers`。

mod brain;
pub(crate) use brain::token_usage;
mod context;
mod control;
pub(crate) use control::{LOOP_NO_ANSWER, MAX_CHAT_CHARS};
mod driver;
mod helpers;
mod init;
mod menu;
mod mods;
mod peers;
pub(crate) use peers::fresh_peer_ids;
mod sensors;
mod status;
mod worker;
#[cfg(test)]
use helpers::render;
use helpers::{
    answer, default_pos, first_frame, local_day, monitor_of, render_rig, render_rig_scene,
};

use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use whisker_core::pose::Pose;
use whisker_core::{
    event::Event,
    geom::{Point, Rect},
    logging::{LogLevel, Logger},
    paths::{AppDirs, display_path, is_safe_id},
    time::{Clock, LocalTime, MonoMs, local_parts},
    world::World,
};
use whisker_platform::{
    info::{Monitor, SensorReport},
    platform::{NamedLock, Platform},
    surface::Surface,
};
use whisker_render::{cat::Look, frame::Frame, scene, text::Font};

/// 同 id 的实例已经在跑。
pub const EXIT_ALREADY_RUNNING: i32 = 3;
/// 连续这么多轮执行效果失败就放弃，多半是显示子系统出了问题。
const MAX_CONSECUTIVE_ERRORS: u32 = 100;
/// 等主循环回话的上限，超时说明主循环卡住了。与服务端读写（各 3s）和客户端（12s）错开。
const CONTROL_TIMEOUT: Duration = Duration::from_secs(4);
/// 主循环已经认领请求时，管道线程额外宽限等回复的时间，避免刚执行完就误报超时。
const CONTROL_CLAIMED_GRACE: Duration = Duration::from_millis(500);
/// 控制请求三态：待处理 / 已被主循环认领 / 已超时作废，消除检查与执行间的 TOCTOU 竞态。
pub(super) const REQ_PENDING: u8 = 0;
pub(super) const REQ_CLAIMED: u8 = 1;
pub(super) const REQ_ABANDONED: u8 = 2;
/// 传感器中枢的命名锁。抢到它的实例负责把使用记录落盘。
const USAGE_HUB_LOCK: &str = "Local\\VooCat-UsageWriter";
/// 非中枢实例隔多久试一次抢锁，中枢退出后按这个节奏接任。
const HUB_ELECT_MS: u64 = 2_000;
/// 中枢接任因故障失败时的最大退避间隔，避免每 2 秒刷屏。
const HUB_ELECT_MAX_MS: u64 = 30_000;
/// 使用记录保留的天数。
const RETENTION_DAYS: u64 = 90;
/// 一轮出错后的退避，避免错误把主循环变成空转。
const ERROR_BACKOFF: Duration = Duration::from_millis(20);
/// 主循环一轮用这么久就算卡过。低级钩子回调的超时系统默认是 300 毫秒，卡过就把钩子重装一遍。
const STALL_WARN: Duration = Duration::from_millis(250);
/// 等大模型回一行数据的上限。首字与后续每一行都受它管，超了就不再等它。
const BRAIN_READ_TIMEOUT: Duration = Duration::from_secs(45);
/// 档案的写入间隔。
const SAVE_EVERY_MS: u64 = 30_000;
/// 退出前留给控制通道把最后一句话写完的时间。
const CONTROL_FLUSH_WAIT: Duration = Duration::from_millis(200);

/// 构造 LLM 客户端并启动大脑工作线程，供启动与设置热重载共用。
pub(super) fn spawn_brain(
    provider: whisker_llm::Provider,
    memory: brain::Memory,
    persona: context::Persona,
) -> Result<brain::Brain, String> {
    whisker_llm::Client::new(BRAIN_READ_TIMEOUT)
        .map_err(|e| e.to_string())
        .and_then(|client| {
            brain::Brain::start(client, provider, memory, persona).map_err(|e| e.to_string())
        })
}

/// 找不到显示器时的虚拟主屏。SSH 会话里就是这样。
fn virtual_monitor() -> Vec<Monitor> {
    vec![Monitor {
        bounds: Rect::new(0, 0, 1920, 1080),
        work: Rect::new(0, 0, 1920, 1040),
        primary: true,
    }]
}

#[derive(Debug, Clone)]
pub struct RunOptions {
    pub id: String,
    pub scale: Option<f32>,
    pub pos: Option<(i32, i32)>,
    pub duration: Option<Duration>,
    pub headless: bool,
}

/// 管道线程转来的控制请求，带一个回话通道与三态原子状态。
struct ControlRequest {
    line: String,
    reply: Sender<String>,
    state: Arc<AtomicU8>,
}

struct App {
    id: String,
    platform: Arc<dyn Platform>,
    surface: Option<Box<dyn Surface>>,
    world: World,
    look: Look,
    /// 中文字体，画气泡用。加载不到就没有气泡。
    font: Option<Font>,
    /// 逻辑像素到物理像素的缩放。
    scale: f32,
    /// 用户用 --scale 钉死了缩放，之后不再跟显示器的 DPI。
    scale_pinned: bool,
    frame: Frame,
    /// 当前帧气泡内可点击动作按钮在 `192×288` 逻辑画布内的命中矩形列表。
    bubble_actions: Vec<whisker_render::bubble::BubbleHit>,
    logger: Logger,
    clock: Clock,
    monitors: Vec<Monitor>,
    /// 窗口当前所在显示器的下标。
    monitor: usize,
    /// 拖动起点在窗口内的坐标。
    drag_anchor: Option<(i32, i32)>,
    /// 是否已跨过拖动阈值并真正发出 `Event::DragStart`。
    drag_active: bool,
    /// 近期短按轻戳的单调时间戳队列。
    poke_times: VecDeque<MonoMs>,
    /// 光标查询失败已经报过一次。
    cursor_warned: bool,
    /// 空闲时长查询失败已经报过一次。
    idle_warned: bool,
    /// 窗口快照枚举失败已经报过一次。
    snapshot_warned: bool,
    /// 快通道单窗查询失败已经报过一次。
    tracked_warned: bool,
    /// 同伴在场心跳写入失败已经报过一次。
    peer_warned: bool,
    /// 测试注入的光标位置与失效时刻。
    cursor_override: Option<(Point, MonoMs)>,
    /// 钩子报过“前台窗口换了”，下一拍要去查。
    focus_dirty: bool,
    last_snapshot: MonoMs,
    /// 上次 100ms 快通道单窗查询的窗口句柄与单调时刻（切换目标窗时立即轮询新句柄）。
    last_fast_poll: Option<(u64, MonoMs)>,
    /// 连穿窗群中除主窗外的其余窗口最近一次 100ms 快通道轮询时刻。
    last_extra_fast_poll: Vec<(u64, MonoMs)>,
    /// 抢到传感器中枢角色时才有，负责把焦点时段落盘。
    usage_log: Option<crate::usage_log::UsageLog>,
    /// 中枢的命名锁。要跟着实例活到退出，一放手别的实例就能抢走角色。
    usage_lock: Option<Box<dyn NamedLock>>,
    /// 上次尝试抢传感器中枢锁的单调时刻。
    last_hub_check: MonoMs,
    /// 下次尝试接任传感器中枢前的等待间隔（故障时指数退避）。
    hub_retry_ms: u64,
    /// 上次同步同伴在场心跳的单调时刻。
    last_peer_sync: Option<MonoMs>,
    /// 通过控制管道收到的同伴位置通知及失效时刻。
    peer_pings: Vec<(whisker_core::event::PeerCat, MonoMs)>,
    /// 显示器分辨率或缩放变了，下一拍重新布局。
    relayout_requested: bool,
    /// 测试注入的空闲时长与失效时刻。
    idle_override: Option<(u64, MonoMs)>,
    /// 测试注入的前台窗口与失效时刻：进程路径、标题、截止。
    focus_override: Option<(String, String, MonoMs)>,
    /// 测试注入的时区偏移与失效时刻。把本地时间挪到别的时间段，验早饭午饭的问候。
    clock_override: Option<(i32, MonoMs)>,
    /// 测试注入的可见窗口列表（Z 序从前到后），优先于慢通道快照与快通道单窗查询。
    windows_override: Option<Vec<whisker_core::perceive::WindowInfo>>,
    /// 清除窗口注入后若真实快照尚未刷新成功，暂缓用残留伪造 ID 调平台 `window_rect`。
    pending_real_snapshot: bool,
    /// 测试注入的密码框焦点开关，优先于 UI Automation 查询。
    password_override: Option<bool>,
    /// 上次查密码框焦点的单调时刻与结果，变了才发事件。
    last_password_check: MonoMs,
    last_password_focus: bool,
    /// 开到了哪几项感知器。
    sensors: Option<SensorReport>,
    frames: u64,
    /// 实时帧率滑窗计数与最近采样值，供调试面板显示。
    fps_window_start: MonoMs,
    fps_window_frames: u64,
    current_fps: f32,
    last_debug_push: MonoMs,
    debug_terrain_cache: Option<driver::DebugTerrainCache>,
    debug_feedback: Option<(u64, String)>,
    debug_feedback_seq: u64,
    debug_log: VecDeque<String>,
    debug_log_seq: u64,
    debug_log_text: String,
    /// `sim-drag --hold-ms` 延迟松手的到期单调时刻；到达后自动补发 `Event::DragEnd`。
    pending_drag_release: Option<MonoMs>,
    started: MonoMs,
    exit_code: Option<i32>,
    dirs: AppDirs,
    /// 实例档案与提醒表的路径。
    profile_path: std::path::PathBuf,
    reminders_path: std::path::PathBuf,
    /// 上次写档案的单调时刻。
    last_save: MonoMs,
    /// 装着的 mod 与它们的现状快照。一个都没装时所有入口都是空操作。
    mods: mods::Mods,
    /// 应用设置（音量、静音、漫步频率与窗顶地形开关）。
    settings: crate::settings::AppSettings,
    /// 当前人设，设置面板热重载大模型时复用。
    persona: context::Persona,
    /// 大模型，没配就是 None，规则版兜底。
    brain: Option<brain::Brain>,
    /// 大模型失败时的播报频率与恢复提示。
    llm_fail: crate::llm_fail::FailureReporter,
    /// 没配大模型时记忆放在这里，配上以后搬进脑子。
    memory_without_brain: brain::Memory,
    /// 会等锁的小事在它上面做。起不来就是 None，加提醒的工具会报没写。
    worker: Option<worker::Worker>,
    /// 这一轮里花在模态菜单上的时间。算主循环卡了多久时扣掉它：菜单开着时消息照常派发。
    modal_time: Duration,
    /// 电脑睡下去的单调时刻，唤醒时按它补算数值。
    suspended_since: Option<MonoMs>,
    /// 上次记进日志的话与行为，变了才再记。
    last_speech: Option<String>,
    last_behavior: Option<whisker_core::behavior::Behavior>,
    log_path: String,
    /// 控制通道的线程只在出错时退出，退出前把原因写在这里。还没写就是还在服务，写过了记一句就置回 None。
    /// headless 与测试没有控制通道。
    pipe_death: Option<Arc<OnceLock<String>>>,
    /// 首次开箱第四幕正在探活或等待「先留着」确认的呼叫参数及请求序号。
    pending_onboard_call: Option<(u64, crate::onboard::Call)>,
    /// 下一个开箱探活请求序号，用于过滤过期异步回包。
    next_onboard_ping_id: u64,
    /// 首次开箱第四幕正在拉取模型列表的请求序号。
    pending_onboard_models_id: Option<u64>,
    /// 下一个开箱模型列表请求序号，用于过滤过期异步回包。
    next_onboard_models_id: u64,
    /// 首次开箱第四幕模型列表的当前状态快照。
    onboard_models: whisker_platform::onboard::OnboardModelsState,
    /// 当前正展示中的常驻提醒（仅在未确认前持有，保存最新改写文案与是否已落盘触发基线）。
    active_reminder: Option<driver::PendingReminder>,
    /// 被当前活跃提醒、快捷聊天或隐私遮罩临时挂起的待展示提醒队列。
    pending_reminders: VecDeque<driver::PendingReminder>,
    /// 上一次同步给平台层开箱输入窗的模式，避免每帧重复刷 Win32 控件。
    last_onboard_ui: whisker_platform::onboard::OnboardUiMode,
}

pub fn run(opts: RunOptions) -> io::Result<i32> {
    let duration = opts.duration;
    let headless = opts.headless;
    let (mut app, control_rx) = match init::bootstrap(opts)? {
        init::Boot::Exit(code) => return Ok(code),
        init::Boot::Ready { app, control_rx } => (app, control_rx),
    };

    // None 表示还没节拍过。
    let mut last_tick: Option<MonoMs> = None;
    let mut errors_in_row = 0u32;
    let mut result = Ok(0);
    loop {
        let now = app.clock.mono();
        if let Some(limit) = duration
            && u128::from(now.0.saturating_sub(app.started.0)) >= limit.as_millis()
        {
            break;
        }
        let timeout = app
            .world
            .ms_until_wake(last_tick.unwrap_or_default(), now)
            .min(u32::MAX as u64) as u32;
        let turn = std::time::Instant::now();
        app.modal_time = Duration::ZERO;
        let alive = match app.surface.as_mut() {
            Some(surface) => surface.pump(timeout),
            None => {
                thread::sleep(Duration::from_millis(u64::from(timeout)));
                true
            }
        };
        if !alive {
            app.logger.info("run", "窗口被销毁");
            break;
        }
        match app.step(&control_rx, &mut last_tick) {
            Ok(()) => errors_in_row = 0,
            Err(e) => {
                errors_in_row += 1;
                app.logger.error("run", &format!("主循环出错：{e}"));
                if errors_in_row >= MAX_CONSECUTIVE_ERRORS {
                    result = Err(e);
                    break;
                }
                thread::sleep(ERROR_BACKOFF);
            }
        }
        app.rearm_after_stall(turn.elapsed());
        // 每 30 秒写一次档案。写失败只记日志，不影响主循环。
        if now.0.saturating_sub(app.last_save.0) >= SAVE_EVERY_MS {
            app.save_profile();
        }
        if let Some(code) = app.exit_code {
            result = Ok(code);
            break;
        }
    }
    peers::remove_presence(&app.dirs.shared_dir().join("peers"), &app.id);
    app.save_profile();
    // 在途的回复救不回来，留一句，事后查“那句怎么没说”有着落。
    if let Some(brain) = app.brain.as_ref()
        && brain.pending_count() > 0
    {
        app.logger.info(
            "run",
            &format!("退出时还有 {} 件没回话，丢下", brain.pending_count()),
        );
    }
    app.logger
        .info("run", &format!("退出，共上屏 {} 帧", app.frames));
    app.platform
        .sync_onboard_ui(&whisker_platform::onboard::OnboardUiMode::Hidden);
    drop(app.surface);
    // 先放开请求通道。退出前这 200 毫秒里再来的请求，管道线程立刻回“实例正在退出”；
    // 不放的话它排进一条再没人读的队列，命令行干等到断连，报出来的是“没有回应”。
    drop(control_rx);
    // 退出前等待后台线程把在途提醒确认/基线写盘收尾。
    if let Some(worker) = app.worker.as_mut()
        && !worker.shutdown(Duration::from_secs(2))
    {
        app.logger
            .warn("run", "退出时后台线程未在 2 秒内收尾，放弃等待");
    }
    // 控制通道的回复由管道线程写，进程一退它可能还没写完，命令行会误以为实例没回应。稍等一下。
    if !headless {
        thread::sleep(CONTROL_FLUSH_WAIT);
    }
    result
}

#[cfg(test)]
mod tests;
