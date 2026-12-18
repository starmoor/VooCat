//! 实例运行时启动引导：日志清理、控制通道监听、存档/配置/mod/大模型加载与开箱触发。

use super::*;

pub(super) enum Boot {
    Exit(i32),
    Ready {
        app: Box<App>,
        control_rx: Receiver<ControlRequest>,
    },
}

pub(super) fn bootstrap(opts: RunOptions) -> io::Result<Boot> {
    if !is_safe_id(&opts.id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("id 只能含小写字母、数字与连字符：{}", opts.id),
        ));
    }
    // 启动早期先解析数据根目录并执行一次性旧目录迁移，确保字体（如 PingFang.ttc）在 UI 初始化前就位。
    let resolved = AppDirs::resolve()?;
    let migration = crate::data_dir::migrate_if_needed(&resolved);
    let dirs = resolved.dirs.clone();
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
    crate::data_dir::log_startup(&mut logger, &resolved, &migration);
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
                return Ok(Boot::Exit(EXIT_ALREADY_RUNNING));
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
            // 坏档案改名留证，不让一只猫因为存档坏了起不来。
            let kept = crate::crash::quarantine_broken(&profile_path);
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
        let d = surface.dpi_scale();
        if d.is_finite() && d > 0.0 {
            scale = d;
        }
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
        bubble_actions: Vec::new(),
        logger,
        clock,
        monitors,
        drag_anchor: None,
        cursor_warned: false,
        idle_warned: false,
        snapshot_warned: false,
        tracked_warned: false,
        peer_warned: false,
        cursor_override: None,
        focus_dirty: true,
        last_snapshot: MonoMs(0),
        last_fast_poll: None,
        last_extra_fast_poll: Vec::new(),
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
        windows_override: None,
        pending_real_snapshot: false,
        password_override: None,
        last_password_check: MonoMs(0),
        last_password_focus: false,
        sensors,
        frames: 0,
        fps_window_start: started,
        fps_window_frames: 0,
        current_fps: 0.0,
        last_debug_push: MonoMs(0),
        debug_terrain_cache: None,
        debug_feedback: None,
        debug_feedback_seq: 0,
        debug_log: VecDeque::new(),
        debug_log_seq: 0,
        debug_log_text: String::new(),
        pending_drag_release: None,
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
        pending_onboard_models_id: None,
        next_onboard_models_id: 1,
        onboard_models: whisker_platform::onboard::OnboardModelsState::default(),
        active_reminder: None,
        pending_reminders: VecDeque::new(),
        last_onboard_ui: whisker_platform::onboard::OnboardUiMode::Hidden,
    };
    app.world.note_mono(started);
    app.world.set_wander(app.settings.wander);
    app.world.set_gaze_mode(app.settings.gaze_mode);
    let _ = app.world.set_window_terrain(app.settings.window_terrain);
    app.try_become_hub(false);
    app.note_mod_reports(&mod_reports);
    app.apply_mod_look();
    // 感知器没开起来时告诉内核，行为层就知道别指望鼠标。
    app.feed(vec![Event::InputAvailable(
        sensors.map(|report| report.input).unwrap_or(false),
    )])?;
    app.relayout()?;
    let init_hour = (app.local_now().0 / 3600) as u8;
    app.feed(vec![Event::LocalHour { hour: init_hour }])?;
    app.load_saved(saved.as_ref(), opts.pos)?;
    for effect in app.world.set_do_not_disturb(app.settings.do_not_disturb) {
        app.execute(effect)?;
    }
    // 提醒表坏了不该拦住一只猫。记一笔，先不带提醒跑，主人改好文件后 reminder add 会通知重读。
    let reminders_loaded = match app.reload_reminders() {
        Ok(()) => true,
        Err(e) => {
            app.logger
                .warn("run", &format!("先不带提醒运行，提醒表的问题在这里：{e}"));
            false
        }
    };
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
            let started = spawn_brain(llm.provider, memory.clone(), persona.clone());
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
    // mod 的工具与人设以及待触发提醒摘要进脑子。没配大模型时这两步什么都不做。
    app.sync_mod_context();
    if reminders_loaded {
        app.refresh_reminders_summary();
    }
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
    Ok(Boot::Ready {
        app: Box::new(app),
        control_rx,
    })
}
