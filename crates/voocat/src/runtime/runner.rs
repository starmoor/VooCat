//! 实例运行时主循环入口：消息泵节拍、错误退避、档案定时落盘与优雅退出收尾。

use std::{io, thread, time::Duration};

use whisker_core::time::MonoMs;

use super::{RunOptions, init, peers};

/// 连续这么多轮执行效果失败就放弃，多半是显示子系统出了问题。
const MAX_CONSECUTIVE_ERRORS: u32 = 100;
/// 一轮出错后的退避，避免错误把主循环变成空转。
const ERROR_BACKOFF: Duration = Duration::from_millis(20);
/// 档案的写入间隔。
const SAVE_EVERY_MS: u64 = 30_000;
/// 退出前留给控制通道把最后一句话写完的时间。
const CONTROL_FLUSH_WAIT: Duration = Duration::from_millis(200);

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
