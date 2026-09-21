//! 实例运行时：主循环。窗口消息、控制通道、节拍翻成 Event 喂给内核，Effect 交给平台执行。
//! 与平台无关：窗口和控制通道都经 Platform trait 拿到，`--headless` 时连窗口都不要。

mod control;
mod sensors;

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use whisker_core::pose::{CAT_TOP, HEAD_CENTER, Pose};
use whisker_core::{
    effect::Effect,
    event::Event,
    geom::{Point, Rect},
    logging::{LogLevel, Logger},
    paths::{AppDirs, display_path, is_safe_id},
    perceive::Lifecycle,
    time::{Clock, MonoMs, local_parts},
    world::{MENU_ITEMS, World},
};
use whisker_platform::{
    info::{Monitor, SensorReport, SessionEvent},
    platform::{NamedLock, Platform},
    surface::{Surface, UiEvent},
};
use whisker_render::{
    cat::{self, Look},
    frame::Frame,
    scene,
    text::Font,
};

/// 同 id 的实例已经在跑。
pub const EXIT_ALREADY_RUNNING: i32 = 3;
/// 连续这么多轮执行效果失败就放弃，多半是显示子系统出了问题。
const MAX_CONSECUTIVE_ERRORS: u32 = 100;
/// 等主循环回话的上限，超时说明主循环卡住了。
const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);
/// 传感器中枢的命名锁。抢到它的实例负责把使用记录落盘。
const USAGE_HUB_LOCK: &str = "Local\\VooCat-UsageWriter";
/// 使用记录保留的天数。
const RETENTION_DAYS: u64 = 90;
/// 初始位置离工作区右下角的边距。
const EDGE_MARGIN: i32 = 24;
/// 一轮出错后的退避，避免错误把主循环变成空转。
const ERROR_BACKOFF: Duration = Duration::from_millis(20);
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

/// 管道线程转来的控制请求，带一个回话通道。
struct ControlRequest {
    line: String,
    reply: Sender<String>,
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
    /// 显示器分辨率或缩放变了，下一拍重新布局。
    relayout_requested: bool,
    /// 测试注入的空闲时长与失效时刻。
    idle_override: Option<(u64, MonoMs)>,
    /// 开到了哪几项感知器。
    sensors: Option<SensorReport>,
    frames: u64,
    started: MonoMs,
    exit_code: Option<i32>,
    dirs: AppDirs,
    log_path: String,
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

    let log_path = dirs.instance_dir(&opts.id).join("logs").join(format!(
        "{}.log",
        local_day(platform.as_ref(), clock.unix()).dashed()
    ));
    let mut logger = Logger::to_file(LogLevel::Info, &log_path)?;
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
        thread::spawn(move || {
            if let Err(e) = listener.serve(Box::new(move |line| answer(&control_tx, line))) {
                eprintln!("voocat: 控制通道出错：{e}");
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
    let frame =
        cat::render(&Pose::default(), &look, scale).ok_or_else(|| io::Error::other("渲染失败"))?;
    let size = Point::new(frame.width as i32, frame.height as i32);
    let primary = Monitor::primary(&monitors)
        .copied()
        .ok_or_else(|| io::Error::other("找不到显示器"))?;
    let pos = opts
        .pos
        .map(|(x, y)| Point::new(x, y))
        .unwrap_or_else(|| default_pos(size, &primary));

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
    // 抢到命名锁的实例负责把使用记录落盘，别的实例只算不写，免得同一段被记几遍。
    // 锁要一直攥在 App 里直到退出：match 分支里绑一下就丢，等于刚拿到角色就放手，
    // 后起的实例照样抢得到，同一段会被写两遍。记录打不开时把锁也放掉，让别的实例有机会接手。
    let (usage_lock, usage_log) = match platform.try_lock(USAGE_HUB_LOCK) {
        Ok(Some(lock)) => match crate::usage_log::UsageLog::open(dirs.shared_dir().join("usage")) {
            Ok(log) => {
                // 只留最近 90 天的记录，更早的删掉。
                let cutoff = local_day(
                    platform.as_ref(),
                    whisker_core::time::UnixMs(
                        clock.unix().0.saturating_sub(RETENTION_DAYS * 86_400_000),
                    ),
                );
                if let Err(e) = log.prune_before(cutoff) {
                    logger.warn("run", &format!("清理旧使用记录失败：{e}"));
                }
                logger.info("run", "本实例负责记录使用时间");
                (Some(lock), Some(log))
            }
            Err(e) => {
                logger.warn("run", &format!("使用记录目录打不开：{e}"));
                (None, None)
            }
        },
        // 名字已被别的实例拿着。不记一句的话，“使用记录怎么没写”在日志里查不出原因。
        Ok(None) => {
            logger.info("run", "使用记录由别的实例负责写，本实例只算不写");
            (None, None)
        }
        Err(e) => {
            logger.warn("run", &format!("抢不到记录使用时间的锁：{e}"));
            (None, None)
        }
    };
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
    let mut app = App {
        id: opts.id,
        platform,
        surface,
        world: World::new(pos, size, primary.work, seed_hasher.finish()),
        look,
        font: Font::load_system().ok(),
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
        usage_log,
        usage_lock,
        relayout_requested: false,
        idle_override: None,
        sensors,
        frames: 0,
        started,
        exit_code: None,
        dirs,
        log_path: display_path(&log_path),
        monitor,
    };
    // 感知器没开起来时告诉内核，行为层就知道别指望鼠标。
    app.feed(vec![Event::InputAvailable(
        sensors.map(|report| report.input).unwrap_or(false),
    )])?;
    app.relayout()?;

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
        if let Some(code) = app.exit_code {
            result = Ok(code);
            break;
        }
    }
    app.logger
        .info("run", &format!("退出，共上屏 {} 帧", app.frames));
    drop(app.surface);
    // 控制通道的回复由管道线程写，进程一退它可能还没写完，命令行会误以为实例没回应。稍等一下。
    if !opts.headless {
        thread::sleep(CONTROL_FLUSH_WAIT);
    }
    result
}

/// 画一整窗：猫加上它此刻的话。没有字体就只画猫。
fn render(app: &App, pose: &Pose) -> io::Result<Frame> {
    let speech = app.font.as_ref().and_then(|font| {
        app.world
            .speech(app.clock.mono())
            .and_then(|text| scene::render(pose, &app.look, Some(text), font, app.scale).ok())
    });
    if let Some(scene) = speech {
        return Ok(scene.frame);
    }
    cat::render(pose, &app.look, app.scale).ok_or_else(|| io::Error::other("渲染失败"))
}

fn default_pos(size: Point, primary: &Monitor) -> Point {
    let work = primary.work;
    Point::new(
        work.right()
            .saturating_sub(size.x)
            .saturating_sub(EDGE_MARGIN)
            .max(work.x),
        work.bottom()
            .saturating_sub(size.y)
            .saturating_sub(EDGE_MARGIN)
            .max(work.y),
    )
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

/// 管道线程：把一行请求转给主循环，等回话。主循环卡死时按超时回复，不让命令行干等。
fn answer(control_tx: &Sender<ControlRequest>, line: &str) -> String {
    let (reply_tx, reply_rx) = mpsc::channel();
    let forwarded = control_tx.send(ControlRequest {
        line: line.trim().to_string(),
        reply: reply_tx,
    });
    if forwarded.is_err() {
        return control::error("实例正在退出").to_string();
    }
    match reply_rx.recv_timeout(CONTROL_TIMEOUT) {
        Ok(reply) => reply,
        Err(_) => control::error("主循环超时未回应").to_string(),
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
        self.answer_control(control_rx);
        let ui_events = self.collect_ui();
        self.feed(ui_events)?;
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
        if self.world.tick_due(*last_tick, now) {
            self.observe(&mut events, now);
            events.push(Event::Tick { now });
            *last_tick = Some(now);
        }
        self.feed(events)?;
        // 行为层要到 R3 才接上。在那之前每拍把信号取走丢掉，不然它们在内核里无限攒着。
        self.world.take_signals();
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

    /// 光标是否压在猫身上不透明的像素上。
    fn on_body(&self, cursor: Point) -> bool {
        self.frame
            .is_opaque_at(cursor.x - self.world.pos.x, cursor.y - self.world.pos.y)
    }

    /// 把窗口事件翻成内核事件。拖动中窗口跟上之前会攒下好几条光标消息，只取最后一条。
    fn collect_ui(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        let Some(surface) = self.surface.as_mut() else {
            return events;
        };
        let mut delta: Option<(i32, i32)> = None;
        for ui in surface.drain() {
            match ui {
                UiEvent::LeftDown { x, y } => {
                    self.drag_anchor = Some((x, y));
                    delta = None;
                    events.push(Event::DragStart {
                        pos: Point::new(x, y),
                    });
                }
                UiEvent::Cursor { x, y } => delta = Some((x, y)),
                UiEvent::LeftUp { .. } => {
                    self.push_drag_delta(&mut events, delta);
                    self.drag_anchor = None;
                    events.push(Event::DragEnd);
                }
                UiEvent::RightUp { .. } => {
                    // 拖动中右键会弹出菜单，菜单的模态循环会抢走鼠标捕获，之后收不到左键松开，
                    // 内核就一直停在拖动态。拖动中不弹菜单。
                    if self.drag_anchor.is_none() {
                        events.push(Event::MenuRequest);
                    }
                }
                UiEvent::Close => events.push(Event::Quit {
                    reason: "窗口被关闭".into(),
                }),
                UiEvent::Mouse { kind, x, y } => events.push(Event::Mouse {
                    pos: Point::new(x, y),
                    kind,
                    now: self.clock.mono(),
                }),
                UiEvent::Key => events.push(Event::Key),
                // 钩子回调要立刻返回，查询留到下一拍。
                UiEvent::ForegroundChanged => self.focus_dirty = true,
                UiEvent::Lifecycle(what) => events.push(Event::Lifecycle {
                    what: match what {
                        SessionEvent::Lock => Lifecycle::Lock,
                        SessionEvent::Unlock => Lifecycle::Unlock,
                        SessionEvent::RemoteConnect => Lifecycle::RemoteConnect,
                        SessionEvent::RemoteDisconnect => Lifecycle::RemoteDisconnect,
                        SessionEvent::Suspend => Lifecycle::Suspend,
                        SessionEvent::Resume => Lifecycle::Resume,
                    },
                    now: self.clock.unix(),
                }),
                UiEvent::DisplayChanged => self.relayout_requested = true,
            }
        }
        self.push_drag_delta(&mut events, delta);
        events
    }

    fn push_drag_delta(&self, events: &mut Vec<Event>, delta: Option<(i32, i32)>) {
        if let (Some(anchor), Some((x, y))) = (self.drag_anchor, delta) {
            events.push(Event::DragDelta {
                dx: x - anchor.0,
                dy: y - anchor.1,
            });
        }
    }

    fn answer_control(&mut self, control_rx: &Receiver<ControlRequest>) {
        while let Ok(request) = control_rx.try_recv() {
            let reply = match control::parse(&request.line) {
                Ok(control) => control::handle(self, control),
                Err(message) => control::error(&message),
            };
            let _ = request.reply.send(reply.to_string());
        }
    }

    /// 执行一个效果。失败会向上传，由主循环决定是忍还是退。
    fn execute(&mut self, effect: Effect) -> io::Result<()> {
        match effect {
            Effect::Log {
                level,
                target,
                message,
            } => self.logger.log(level, &target, &message),
            Effect::Quit { code } => self.exit_code = Some(code),
            Effect::MoveWindow { pos } => {
                if let Some(surface) = self.surface.as_mut() {
                    surface.move_to(pos)?;
                }
                self.follow_monitor(false)?;
            }
            Effect::SetClickThrough { on } => {
                if let Some(surface) = self.surface.as_mut() {
                    surface.set_click_through(on)?;
                }
            }
            Effect::CaptureMouse { on } => {
                if let Some(surface) = self.surface.as_mut() {
                    surface.capture_mouse(on);
                }
            }
            Effect::Present => {
                let pose = self.world.pose(self.clock.mono());
                self.frame = render(self, &pose)?;
                self.frames += 1;
                if let Some(surface) = self.surface.as_mut() {
                    surface.present(&self.frame)?;
                }
            }
            Effect::RecordUsage(span) => {
                if let Some(log) = self.usage_log.as_mut() {
                    // 单条写失败只记日志，不影响主循环。
                    if let Err(e) = log.append(&span, self.platform.local_offset_secs(span.start)) {
                        self.logger.warn("usage", &format!("焦点时段没写进盘：{e}"));
                    }
                }
            }
            Effect::ShowMenu => {
                let picked = match self.surface.as_mut() {
                    Some(surface) => surface.popup_menu(MENU_ITEMS)?,
                    None => None,
                };
                if let Some(item) = picked {
                    for effect in self.world.handle(Event::Menu { item }) {
                        self.execute(effect)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// 显示器分辨率或缩放变了。手里的显示器列表是启动时抄的，先重新枚举再布局，
    /// 否则窗口还按旧的工作区被夹着，分辨率变小后可能整只留在屏幕外。
    fn monitors_changed(&mut self) -> io::Result<()> {
        match self.platform.monitors() {
            Ok(list) if !list.is_empty() => self.monitors = list,
            Ok(_) => self.logger.warn("run", "显示器一枚都没有，沿用原来的列表"),
            Err(e) => self
                .logger
                .warn("run", &format!("重新枚举显示器失败，沿用原来的列表：{e}")),
        }
        self.follow_monitor(true)
    }

    /// 窗口挪了之后看它是否换了显示器，或者所在显示器的 DPI 变了。
    /// `force` 为真时即使都没变也重新布局，显示器本身变了的时候用。
    fn follow_monitor(&mut self, force: bool) -> io::Result<()> {
        let center = self.world.rect().center();
        let index = Monitor::index_containing(&self.monitors, center).unwrap_or(self.monitor);
        let dpi = match self.surface.as_ref() {
            Some(surface) => surface.dpi_scale(),
            None => self.scale,
        };
        let dpi_changed = !self.scale_pinned && (dpi - self.scale).abs() > 0.01;
        if index == self.monitor && !dpi_changed && !force {
            return Ok(());
        }
        self.monitor = index;
        if dpi_changed {
            self.scale = dpi;
            self.logger.info("run", &format!("缩放变为 {:.2}", dpi));
        }
        self.relayout()
    }

    /// 把当前的窗口尺寸、可活动范围、头部位置告诉内核。
    fn relayout(&mut self) -> io::Result<()> {
        let probe = render(self, &self.world.pose(self.clock.mono()))?;
        let size = Point::new(probe.width as i32, probe.height as i32);
        // 可活动范围是所有显示器工作区的并集，猫才能被拖到副屏去。
        let work = self
            .monitors
            .iter()
            .filter(|m| m.work.w > 0 && m.work.h > 0)
            .map(|m| m.work)
            .reduce(Rect::union)
            .unwrap_or_default();
        // 头在窗口里的位置：猫那块区域上方还留着放气泡的 96。
        let head_offset = Point::new(
            (HEAD_CENTER.0 * self.scale).round() as i32,
            ((CAT_TOP + HEAD_CENTER.1) * self.scale).round() as i32,
        );
        self.feed(vec![Event::Layout {
            size,
            work,
            head_offset,
            scale: self.scale,
        }])
    }
}

#[cfg(test)]
mod tests;
