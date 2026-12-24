//! 实例运行时启动引导：日志清理、控制通道监听、存档/配置/mod/大模型加载与开箱触发。
//! 子模块导航：启动后装配 `post_boot`，启动前置装配 `setup`。

mod post_boot;
mod setup;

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
    if !opts.headless {
        crate::updater::cleanup_old_binary();
    }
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
    let Some(pipe_death) =
        setup::open_control_pipe(&opts, platform.as_ref(), &mut logger, control_tx)
    else {
        return Ok(Boot::Exit(EXIT_ALREADY_RUNNING));
    };

    let monitors = setup::load_monitors(platform.as_ref(), &mut logger);
    let mut scale = opts.scale.unwrap_or(1.0);
    let (font, worker, settings) = setup::load_font_worker_settings(&dirs, &mut logger);
    let mut look = Look::orange();
    look.accessories = settings.accessory_set();
    let frame = first_frame(&look, scale)?;
    let size = Point::new(frame.width as i32, frame.height as i32);
    let primary = Monitor::primary(&monitors)
        .copied()
        .ok_or_else(|| io::Error::other("找不到显示器"))?;
    // 位置优先级：命令行给的、上次存档里的、默认的右下角。
    let profile_path = dirs.instance_dir(&opts.id).join("profile.json");
    let saved = setup::load_profile(&profile_path, &mut logger);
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
            let pet_mul = whisker_platform::settings::pet_scale_factor(settings.pet_scale_pct);
            scale = whisker_core::geom::safe_scale(d * pet_mul);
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
    let startup_update_rx = (!opts.headless)
        .then(|| spawn_startup_update_check(&dirs))
        .flatten();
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
        standalone_bubble: StandaloneBubbleState::default(),
        logger,
        clock,
        monitors,
        drag_anchor: None,
        drag_active: false,
        poke_times: VecDeque::new(),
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
        bio_debug: driver::BioDebugRuntime::default(),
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
        pending_sticky_notes: None,
        update_quit: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        startup_update_rx,
        christmas: menu::christmas::ChristmasEggState::default(),
    };
    post_boot::finalize_app(
        &mut app,
        saved.as_ref(),
        opts.pos,
        opts.headless,
        started,
        sensors,
        &mod_reports,
    )?;
    Ok(Boot::Ready {
        app: Box::new(app),
        control_rx,
    })
}

fn spawn_startup_update_check(
    dirs: &AppDirs,
) -> Option<Receiver<whisker_platform::settings::UpdateCheckOutcome>> {
    let prefs = crate::updater::load_prefs(dirs);
    if !prefs.auto_check {
        return None;
    }
    if crate::updater::normalize_update_url(&prefs.custom_url).is_err() {
        return None;
    }
    let custom_url = prefs.custom_url;
    let (tx, rx) = mpsc::channel();
    let _ = thread::Builder::new()
        .name("voocat-update-check".into())
        .spawn(move || {
            thread::sleep(Duration::from_secs(15));
            if let Ok(outcome @ whisker_platform::settings::UpdateCheckOutcome::Available(_)) =
                crate::updater::check_for_updates(&custom_url)
            {
                let _ = tx.send(outcome);
            }
        });
    Some(rx)
}
