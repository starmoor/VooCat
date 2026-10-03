//! 实例运行时：主循环。窗口消息、控制通道、节拍翻成 Event 喂给内核，Effect 交给平台执行。
//! 与平台无关：窗口和控制通道都经 Platform trait 拿到，`--headless` 时连窗口都不要。

mod brain;
mod context;
mod control;
pub(crate) use control::{LOOP_NO_ANSWER, MAX_CHAT_CHARS};
mod driver;
mod mods;
mod peers;
mod sensors;
mod status;
mod worker;

use std::{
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
    logger: Logger,
    clock: Clock,
    monitors: Vec<Monitor>,
    /// 窗口当前所在显示器的下标。
    monitor: usize,
    /// 拖动起点在窗口内的坐标。
    drag_anchor: Option<(i32, i32)>,
    /// 光标查询失败已经报过一次。
    cursor_warned: bool,
    /// 空闲时长查询失败已经报过一次。
    idle_warned: bool,
    /// 窗口快照枚举失败已经报过一次。
    snapshot_warned: bool,
    /// 测试注入的光标位置与失效时刻。
    cursor_override: Option<(Point, MonoMs)>,
    /// 钩子报过“前台窗口换了”，下一拍要去查。
    focus_dirty: bool,
    last_snapshot: MonoMs,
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
    /// 音量与静音设置。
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
    /// 上一次同步给平台层开箱输入窗的模式，避免每帧重复刷 Win32 控件。
    last_onboard_ui: whisker_platform::onboard::OnboardUiMode,
}

pub fn run(opts: RunOptions) -> io::Result<i32> {
    if !is_safe_id(&opts.id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("id 只能含小写字母、数字与连字符：{}", opts.id),
        ));
    }
    let dirs = AppDirs::detect()?;
    dirs.ensure()?;
    let clock = Clock::new();
    let platform: Arc<dyn Platform> = Arc::from(crate::commands::default_platform());

    // 先清理过期日志与孤儿临时文件，再打开当日日志，避免误删或锁冲突。
    let cleanup = crate::crash::cleanup_stale_files(&dirs, &opts.id, std::time::SystemTime::now());
    let log_path = dirs.instance_dir(&opts.id).join("logs").join(format!(
        "{}.log",
        local_day(platform.as_ref(), clock.unix()).dashed()
    ));
    let mut logger = Logger::to_file(LogLevel::Info, &log_path)?;
    if cleanup.total() > 0 {
        logger.info(
            "run",
            &format!(
                "启动清理过期文件：日志 {} 份、崩溃报告 {} 份、孤儿临时文件 {} 份",
                cleanup.removed_logs, cleanup.removed_crashes, cleanup.removed_temps
            ),
        );
    }
    logger.info(
        "run",
        &format!(
            "voocat {} 启动 id={} 平台={} headless={}",
            crate::cli::VERSION,
            opts.id,
            platform.name(),
            opts.headless
        ),
    );
    match platform.session() {
        Ok(s) => logger.info(
            "run",
            &format!("会话 {} 交互 {} 提权 {}", s.id, s.interactive, s.elevated),
        ),
        Err(e) => logger.warn("run", &format!("查不到会话信息：{e}")),
    }

    let (control_tx, control_rx) = mpsc::channel::<ControlRequest>();
    let mut pipe_death = None;
    if !opts.headless {
        // 先占住控制通道。占不住就是同 id 的实例已经在跑。
        let listener = match platform.open_control(&opts.id) {
            Ok(listener) => listener,
            Err(e) => {
                logger.error(
                    "run",
                    &format!("控制通道占不住，同 id 的实例可能已在跑：{e}"),
                );
                return Ok(EXIT_ALREADY_RUNNING);
            }
        };
        // 线程出错退出后实例照常跑，status、stop 却从此连不上。stderr 那句经计划任务投出去的实例没人看，
        // 原因另记一份，主循环每轮看一眼再写进实例日志。
        let death = Arc::new(OnceLock::new());
        let slot = Arc::clone(&death);
        pipe_death = Some(death);
        thread::spawn(move || {
            if let Err(e) = listener.serve(Box::new(move |line| answer(&control_tx, line))) {
                eprintln!("voocat: 控制通道出错：{e}");
                let _ = slot.set(e.to_string());
            }
        });
    }

    let monitors = match platform.monitors() {
        Ok(list) if !list.is_empty() => list,
        Ok(_) => {
            logger.warn("run", "一枚显示器都没有，改用虚拟主屏");
            virtual_monitor()
        }
        Err(e) => {
            logger.warn("run", &format!("枚举显示器失败，改用虚拟主屏：{e}"));
            virtual_monitor()
        }
    };
    let mut scale = opts.scale.unwrap_or(1.0);
    let look = Look::orange();
    let frame = first_frame(&look, scale)?;
    let size = Point::new(frame.width as i32, frame.height as i32);
    let primary = Monitor::primary(&monitors)
        .copied()
        .ok_or_else(|| io::Error::other("找不到显示器"))?;
    // 位置优先级：命令行给的、上次存档里的、默认的右下角。
    let profile_path = dirs.instance_dir(&opts.id).join("profile.json");
    let saved = match crate::profile::load(&profile_path) {
        Ok(saved) => saved,
        Err(e) => {
            // 坏档案改名留证，不让一只猫因为存档坏了起不来。改不成也要照实说，比如文件被别的进程占着，
            // 否则日志写着“已改名”，实际上三十秒后它就被新档案盖掉了。
            let broken = profile_path.with_extension("json.broken");
            let kept = match std::fs::rename(&profile_path, &broken) {
                Ok(()) => format!("已改名成 {}", display_path(&broken)),
                Err(rename_err) => {
                    format!("想改名成 {} 但没改成：{rename_err}", display_path(&broken))
                }
            };
            logger.warn("run", &format!("档案读不出来，{kept}：{e}"));
            None
        }
    };
    let reminders_path = dirs.config_dir().join("reminders.json");
    let pos = opts
        .pos
        .map(|(x, y)| Point::new(x, y))
        .or_else(|| saved.as_ref().map(|p| Point::new(p.pos.0, p.pos.1)))
        .unwrap_or_else(|| default_pos(size, &primary));

    // mod 的 init.lua 跑在主线程上，一个 mod 最多五百万条指令。装不上的几个都不算失败：报告记进日志，
    // `voocat mod list` 也看得到。放在开窗之前，钩子也就还没装：装好之后主线程卡过系统的超时，
    // 低级钩子会被悄悄摘掉，主循环里有重装那一步，启动路径上没有。
    let (mods, mod_reports) = mods::Mods::load(dirs.mods_dir(), &clock);
    let mut surface = if opts.headless {
        None
    } else {
        Some(platform.open_surface(pos, size)?)
    };
    // 感知器开不全不影响窗口工作，只把开到哪几项记下来。
    let mut sensors = None;
    if let Some(surface) = surface.as_mut() {
        match surface.start_sensors() {
            Ok(report) => {
                logger.info(
                    "run",
                    &format!(
                        "感知器：鼠标 {} 键盘 {} 前台 {} 会话 {}",
                        report.input, report.keyboard, report.foreground, report.session
                    ),
                );
                sensors = Some(report);
            }
            Err(e) => logger.warn("run", &format!("感知器没开起来，猫不再感知外界：{e}")),
        }
    }
    // 传感器中枢的锁在建完 App 后统一通过 try_become_hub 抢，后续中枢退出时也走同一条路接任。
    if opts.scale.is_none()
        && let Some(surface) = surface.as_ref()
    {
        scale = surface.dpi_scale();
    }
    logger.info(
        "run",
        &format!(
            "位置 {} {} 缩放 {:.2} 显示器 {} 块",
            pos.x,
            pos.y,
            scale,
            monitors.len()
        ),
    );

    let mut seed_hasher = DefaultHasher::new();
    opts.id.hash(&mut seed_hasher);
    let started = clock.mono();
    // 显示器列表里主屏不一定排第一，下标按窗口落点找。
    let monitor = monitor_of(&monitors, pos, size);
    // 字体加载不到就没有气泡。降级可以，但要留一句日志，不然“猫怎么不说话”查不出原因。
    let font = match Font::load_system() {
        Ok(font) => Some(font),
        Err(e) => {
            logger.warn("run", &format!("找不到中文字体，猫不显示气泡：{e}"));
            None
        }
    };
    let worker = match worker::Worker::spawn() {
        Ok(worker) => Some(worker),
        Err(e) => {
            logger.warn("run", &format!("后台线程起不来，加提醒的工具用不了：{e}"));
            None
        }
    };
    let settings = match crate::settings::load(&dirs) {
        Ok(s) => s,
        Err(e) => {
            if e.kind() == io::ErrorKind::InvalidData {
                let kept = crate::crash::quarantine_broken(&crate::settings::path(&dirs));
                logger.warn("run", &format!("设置文件读不出来，{kept}，先用默认值：{e}"));
            } else {
                logger.warn("run", &format!("设置文件读不出来，先用默认值：{e}"));
            }
            crate::settings::AppSettings::default()
        }
    };
    let mut app = App {
        id: opts.id,
        platform,
        surface,
        world: World::new(pos, size, primary.work, seed_hasher.finish()),
        look,
        font,
        scale,
        scale_pinned: opts.scale.is_some(),
        frame,
        logger,
        clock,
        monitors,
        drag_anchor: None,
        cursor_warned: false,
        idle_warned: false,
        snapshot_warned: false,
        cursor_override: None,
        focus_dirty: true,
        last_snapshot: MonoMs(0),
        usage_log: None,
        usage_lock: None,
        last_hub_check: started,
        hub_retry_ms: HUB_ELECT_MS,
        last_peer_sync: None,
        peer_pings: Vec::new(),
        relayout_requested: false,
        idle_override: None,
        focus_override: None,
        clock_override: None,
        password_override: None,
        last_password_check: MonoMs(0),
        last_password_focus: false,
        sensors,
        frames: 0,
        fps_window_start: started,
        fps_window_frames: 0,
        current_fps: 0.0,
        last_debug_push: MonoMs(0),
        started,
        exit_code: None,
        dirs,
        profile_path,
        reminders_path,
        last_save: MonoMs(0),
        mods,
        settings,
        persona: context::Persona::default(),
        brain: None,
        llm_fail: crate::llm_fail::FailureReporter::default(),
        memory_without_brain: brain::Memory::default(),
        worker,
        modal_time: Duration::ZERO,
        suspended_since: None,
        last_speech: None,
        last_behavior: None,
        log_path: display_path(&log_path),
        monitor,
        pipe_death,
        pending_onboard_call: None,
        next_onboard_ping_id: 1,
        last_onboard_ui: whisker_platform::onboard::OnboardUiMode::Hidden,
    };
    app.try_become_hub(false);
    app.note_mod_reports(&mod_reports);
    app.apply_mod_look();
    // 感知器没开起来时告诉内核，行为层就知道别指望鼠标。
    app.feed(vec![Event::InputAvailable(
        sensors.map(|report| report.input).unwrap_or(false),
    )])?;
    app.relayout()?;
    app.load_saved(saved.as_ref(), opts.pos)?;
    // 提醒表坏了不该拦住一只猫。记一笔，先不带提醒跑，主人改好文件后 reminder add 会通知重读。
    if let Err(e) = app.reload_reminders() {
        app.logger
            .warn("run", &format!("先不带提醒运行，提醒表的问题在这里：{e}"));
    }
    // 大模型与记忆都从档案和配置里来。没配大模型时记忆留着，配上就用。
    let persona_path = app.dirs.config_dir().join("persona.toml");
    let (persona, persona_warning) = context::load_persona(&persona_path);
    if let Some(warning) = persona_warning {
        app.logger.warn("run", &warning);
    }
    app.persona = persona.clone();
    let memory = brain::Memory {
        notes: saved.as_ref().map(|p| p.memory.clone()).unwrap_or_default(),
    };
    match crate::llm_config::choose(&app.dirs) {
        Ok(crate::llm_config::Choice::Ready(llm)) => {
            let described = llm.describe();
            let source = llm.source.clone();
            // 大模型是锦上添花：客户端起不来、线程起不来都不该拦住一只猫。
            let started = whisker_llm::Client::new(BRAIN_READ_TIMEOUT)
                .map_err(|e| e.to_string())
                .and_then(|client| {
                    brain::Brain::start(client, llm.provider, memory.clone(), persona.clone())
                        .map_err(|e| e.to_string())
                });
            match started {
                Ok(brain) => {
                    app.logger
                        .info("run", &format!("大模型 {described}，配置来自 {source}"));
                    app.brain = Some(brain);
                }
                Err(e) => {
                    app.logger
                        .warn("run", &format!("大模型起不来，先用规则版：{e}"));
                    app.memory_without_brain = memory;
                }
            }
        }
        // 关掉与没配都是正常的，起不来才要人看。
        Ok(crate::llm_config::Choice::Disabled) => {
            app.logger.info("run", "配置里关了大模型，用规则版的心思");
            app.memory_without_brain = memory;
        }
        Ok(crate::llm_config::Choice::Missing) => {
            app.logger.info("run", "没配大模型，用规则版的心思");
            app.memory_without_brain = memory;
        }
        Err(e) => {
            app.logger
                .warn("run", &format!("大模型配置有问题，先用规则版：{e}"));
            if let Some(kind) = crate::llm_fail::CallFailure::from_config_error(&e) {
                let now = app.clock.mono();
                if let Some(line) = app.llm_fail.on_react_failure(kind, now) {
                    app.world.say(line, now, crate::llm_fail::FAILURE_SPEECH_MS);
                }
            }
            app.memory_without_brain = memory;
        }
    }
    // mod 的工具与人设进脑子。没配大模型时这步什么都不做。
    app.sync_mod_context();
    // 首次运行或上次开箱没走完时进入开箱状态机（headless 跳过，测试可通过 sim-onboard 显式进入）。
    if !opts.headless {
        let progress = crate::onboard::Progress::load(&app.dirs);
        if !progress.done {
            let act = if !progress.calmed {
                whisker_core::onboard::OnboardAct::Package
            } else if !progress.named {
                whisker_core::onboard::OnboardAct::Nameplate
            } else if !progress.called {
                whisker_core::onboard::OnboardAct::Call
            } else {
                whisker_core::onboard::OnboardAct::Settle
            };
            app.feed(vec![Event::OnboardStart {
                act,
                replay: false,
                name: app.persona.name.clone(),
                now: app.clock.mono(),
            }])?;
            app.sync_onboard_ui();
        }
    }

    // None 表示还没节拍过。
    let mut last_tick: Option<MonoMs> = None;
    let mut errors_in_row = 0u32;
    let mut result = Ok(0);
    loop {
        let now = app.clock.mono();
        if let Some(limit) = opts.duration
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
    // 控制通道的回复由管道线程写，进程一退它可能还没写完，命令行会误以为实例没回应。稍等一下。
    if !opts.headless {
        thread::sleep(CONTROL_FLUSH_WAIT);
    }
    result
}

/// 画一整窗：猫加上它此刻的话。没有字体就只画猫，窗口大小不变。
/// 每一帧都是整窗，所以说话与收话时窗口不改尺寸，猫也不会上下跳；`relayout` 报给内核的
/// 头部位置里带着气泡区的 96，只有整窗才对得上。
#[cfg(test)]
fn render(app: &App, pose: &Pose) -> io::Result<Frame> {
    render_rig(app, &whisker_core::rig::RigPose::from_pose(pose))
}

/// 按连续骨骼姿态画一整窗：猫加上它此刻的话。
fn render_rig(app: &App, rig: &whisker_core::rig::RigPose) -> io::Result<Frame> {
    let speech = app.font.as_ref().and(app.world.speech(app.clock.mono()));
    let onboard = app.world.onboard_visual();
    scene::render_rig_with_onboard(
        rig,
        &app.look,
        speech,
        onboard.as_ref(),
        app.font.as_ref(),
        app.scale,
    )
    .map(|scene| scene.frame)
}

/// 开窗前的第一帧：默认姿态的猫站在整窗里，没有话，所以用不着字体。
/// 窗口按它的尺寸开，首帧上屏才不用改窗口大小。
fn first_frame(look: &Look, scale: f32) -> io::Result<Frame> {
    scene::render(&Pose::default(), look, None, None, scale)
        .map(|scene| scene.frame)
        .map_err(|e| io::Error::other(format!("渲染失败：{e}")))
}

/// 开窗的位置是主屏上的窝：右下角往里留一点边。与换屏时搬窝用的是内核里同一个算法。
fn default_pos(size: Point, primary: &Monitor) -> Point {
    whisker_core::behavior::home_nest(&primary.work, &Rect::new(0, 0, size.x, size.y))
}

/// 窗口落在这块屏幕上就用哪块显示器的下标。写死 0 会在副屏排前面时把窗口夹到别的屏。
fn monitor_of(monitors: &[Monitor], pos: Point, size: Point) -> usize {
    let center = Rect::new(pos.x, pos.y, size.x, size.y).center();
    Monitor::index_containing(monitors, center).unwrap_or(0)
}

fn local_day(
    platform: &dyn Platform,
    unix: whisker_core::time::UnixMs,
) -> whisker_core::time::LocalDay {
    local_parts(unix, platform.local_offset_secs(unix)).0
}

/// 管道线程：把一行请求转给主循环，等回话。主循环卡死时通过原子 CAS 标为作废，彻底避免幽灵执行。
fn answer(control_tx: &Sender<ControlRequest>, line: &str) -> String {
    let (reply_tx, reply_rx) = mpsc::channel();
    let state = Arc::new(AtomicU8::new(REQ_PENDING));
    let forwarded = control_tx.send(ControlRequest {
        line: line.trim().to_string(),
        reply: reply_tx,
        state: Arc::clone(&state),
    });
    if forwarded.is_err() {
        return control::error("实例正在退出").to_string();
    }
    match reply_rx.recv_timeout(CONTROL_TIMEOUT) {
        Ok(reply) => reply,
        Err(_) => {
            if state
                .compare_exchange(
                    REQ_PENDING,
                    REQ_ABANDONED,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_err()
                && let Ok(reply) = reply_rx.recv_timeout(CONTROL_CLAIMED_GRACE)
            {
                return reply;
            }
            control::error(control::LOOP_NO_ANSWER).to_string()
        }
    }
}

impl App {
    /// 处理一轮：控制请求、窗口事件、光标轮询、节拍。
    fn step(
        &mut self,
        control_rx: &Receiver<ControlRequest>,
        last_tick: &mut Option<MonoMs>,
    ) -> io::Result<()> {
        let now = self.clock.mono();
        self.report_pipe_death();
        self.answer_control(control_rx);
        self.poll_brain();
        self.poll_worker();
        let ui_events = self.collect_ui();
        self.feed(ui_events)?;
        self.poll_onboard_ui()?;
        if self.relayout_requested {
            self.relayout_requested = false;
            self.monitors_changed()?;
        }
        // 抓不到窗口外的松开事件时，靠左键状态发现已经松手，否则内核会一直停在拖动态。
        if self.drag_anchor.is_some() && !matches!(self.platform.left_button_down(), Ok(true)) {
            self.drag_anchor = None;
            self.feed(vec![Event::DragEnd])?;
        }
        // 控制请求或窗口消息已经要退出了，不再多轮询、多画一帧。
        if self.exit_code.is_some() {
            return Ok(());
        }
        // 光标放在窗口事件之后查：拖动刚挪过窗口，命中测试要拿挪完的位置算。
        // 查不到就沿用上一次的位置，比如没有交互桌面时。只报一次，别刷屏。
        let mut events = Vec::new();
        match self.polled_cursor() {
            Ok(Some(cursor)) => events.push(Event::Cursor {
                pos: cursor,
                on_body: self.on_body(cursor),
            }),
            Ok(None) => {}
            Err(e) => {
                if !self.cursor_warned {
                    self.cursor_warned = true;
                    self.logger
                        .warn("run", &format!("查不到光标位置，猫不再跟随鼠标：{e}"));
                }
            }
        }
        // 节拍按帧间隔来。光标轮询与窗口消息都会把主循环提前叫醒，那时只更新状态，不多画一帧。
        let ticked = self.world.tick_due(*last_tick, now);
        if ticked {
            self.observe(&mut events, now);
            events.push(Event::Tick { now });
            *last_tick = Some(now);
        }
        self.feed(events)?;
        self.sync_onboard_ui();
        // 心思在内核里已经读过信号。取出来转给订阅了 signal 的 mod；取走的只有心思看过的那一段，
        // 不取会越攒越多。开箱期间不派发给 mod。
        let onboarding = self.world.is_onboarding();
        for signal in self.world.take_signals() {
            if !onboarding {
                self.mod_signal(&signal);
            }
        }
        if ticked {
            if !onboarding {
                self.mod_timers(now);
                self.flush_mod_speech();
            }
            self.maybe_update_debug_window(now, false);
        }
        Ok(())
    }

    /// 把一批事件依次喂给内核，逐个执行效果。
    fn feed(&mut self, events: Vec<Event>) -> io::Result<()> {
        for event in events {
            for effect in self.world.handle(event) {
                self.execute(effect)?;
            }
        }
        Ok(())
    }

    /// 抢传感器中枢命名锁：抢到后打开使用记录并攥住锁直到退出；中枢退出时由别的实例自动接任。
    /// 记录目录打不开时立刻放锁，让别的实例有机会接手。
    pub(super) fn try_become_hub(&mut self, takeover: bool) -> bool {
        if self.usage_lock.is_some() {
            return true;
        }
        match self.platform.try_lock(USAGE_HUB_LOCK) {
            Ok(Some(lock)) => {
                match crate::usage_log::UsageLog::open(self.dirs.shared_dir().join("usage")) {
                    Ok(log) => {
                        let cutoff = local_day(
                            self.platform.as_ref(),
                            whisker_core::time::UnixMs(
                                self.clock
                                    .unix()
                                    .0
                                    .saturating_sub(RETENTION_DAYS * 86_400_000),
                            ),
                        );
                        if let Err(e) = log.prune_before(cutoff) {
                            self.logger.warn("run", &format!("清理旧使用记录失败：{e}"));
                        }
                        if takeover {
                            self.logger
                                .info("run", "接任传感器中枢，开始负责记录使用时间");
                        } else {
                            self.logger.info("run", "本实例负责记录使用时间");
                        }
                        self.usage_lock = Some(lock);
                        self.usage_log = Some(log);
                        self.hub_retry_ms = HUB_ELECT_MS;
                        true
                    }
                    Err(e) => {
                        self.logger.warn("run", &format!("使用记录目录打不开：{e}"));
                        drop(lock);
                        self.hub_retry_ms = (self.hub_retry_ms * 2).min(HUB_ELECT_MAX_MS);
                        false
                    }
                }
            }
            Ok(None) => {
                if !takeover {
                    self.logger
                        .info("run", "使用记录由别的实例负责写，本实例只算不写");
                }
                self.hub_retry_ms = HUB_ELECT_MS;
                false
            }
            Err(e) => {
                if !takeover {
                    self.logger
                        .warn("run", &format!("抢不到记录使用时间的锁：{e}"));
                }
                self.hub_retry_ms = (self.hub_retry_ms * 2).min(HUB_ELECT_MAX_MS);
                false
            }
        }
    }

    /// 控制通道的线程只会因为出错才退出。它退了以后实例看着一切正常，status、stop 却连不上，
    /// 所以每轮看一眼，死了就把原因记进实例日志，只记一次。
    fn report_pipe_death(&mut self) {
        if let Some(death) = &self.pipe_death
            && let Some(reason) = death.get()
        {
            self.logger.error(
                "run",
                &format!("控制通道停了，status、stop 从此连不上这个实例：{reason}"),
            );
            self.pipe_death = None;
        }
    }

    /// 这一拍该用的光标位置：测试注入优先，其次是真实光标。真实光标查不到时把错误带出去。
    fn polled_cursor(&self) -> io::Result<Option<Point>> {
        let now = self.clock.mono();
        if let Some((pos, until)) = self.cursor_override
            && now <= until
        {
            return Ok(Some(pos));
        }
        self.platform.cursor_pos().map(Some)
    }

    /// 此刻的本地时间，给大模型拼提示词用。与节拍用同一个时区，测试注入的时段两边一致。
    pub(super) fn local_now(&self) -> LocalTime {
        let now = self.clock.unix();
        local_parts(now, self.local_offset(self.clock.mono())).1
    }

    /// 光标是否压在猫身上不透明的像素上。
    fn on_body(&self, cursor: Point) -> bool {
        self.frame
            .is_opaque_at(cursor.x - self.world.pos.x, cursor.y - self.world.pos.y)
    }
}

#[cfg(test)]
mod tests;
