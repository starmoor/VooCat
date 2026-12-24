//! 启动前置装配辅助：控制通道监听、显示器枚举、档案与设置加载、字体及后台线程启动。

use std::path::Path;

use super::super::*;

pub(super) type PipeDeathSlot = Option<Arc<OnceLock<String>>>;

pub(super) fn open_control_pipe(
    opts: &RunOptions,
    platform: &dyn Platform,
    logger: &mut Logger,
    control_tx: Sender<ControlRequest>,
) -> Option<PipeDeathSlot> {
    if opts.headless {
        return Some(None);
    }
    // 自动更新重启时旧进程可能仍在释放命名管道，短轮询等待其退出后再抢占控制通道。
    let max_attempts = if std::env::var_os(crate::updater::RELAUNCH_ENV_FLAG).is_some() {
        100
    } else {
        1
    };
    let mut last_err = None;
    let mut listener_opt = None;
    for attempt in 0..max_attempts {
        match platform.open_control(&opts.id) {
            Ok(listener) => {
                listener_opt = Some(listener);
                break;
            }
            Err(e) => {
                last_err = Some(e);
                if attempt + 1 < max_attempts {
                    thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
    let Some(listener) = listener_opt else {
        if let Some(e) = last_err {
            logger.error(
                "run",
                &format!("控制通道占不住，同 id 的实例可能已在跑：{e}"),
            );
        }
        return None;
    };
    // 线程出错退出后实例照常跑，status、stop 却从此连不上。stderr 那句经计划任务投出去的实例没人看，
    // 原因另记一份，主循环每轮看一眼再记进实例日志。
    let death = Arc::new(OnceLock::new());
    let slot = Arc::clone(&death);
    thread::spawn(move || {
        if let Err(e) = listener.serve(Box::new(move |line| answer(&control_tx, line))) {
            eprintln!("voocat: 控制通道出错：{e}");
            let _ = slot.set(e.to_string());
        }
    });
    Some(Some(death))
}

pub(super) fn load_monitors(platform: &dyn Platform, logger: &mut Logger) -> Vec<Monitor> {
    match platform.monitors() {
        Ok(list) if !list.is_empty() => list,
        Ok(_) => {
            logger.warn("run", "一枚显示器都没有，改用虚拟主屏");
            virtual_monitor()
        }
        Err(e) => {
            logger.warn("run", &format!("枚举显示器失败，改用虚拟主屏：{e}"));
            virtual_monitor()
        }
    }
}

pub(super) fn load_profile(
    profile_path: &Path,
    logger: &mut Logger,
) -> Option<crate::profile::Profile> {
    match crate::profile::load(profile_path) {
        Ok(saved) => saved,
        Err(e) => {
            // 坏档案改名留证，不让一只猫因为存档坏了起不来。
            let kept = crate::crash::quarantine_broken(profile_path);
            logger.warn("run", &format!("档案读不出来，{kept}：{e}"));
            None
        }
    }
}

pub(super) fn load_font_worker_settings(
    dirs: &AppDirs,
    logger: &mut Logger,
) -> (
    Option<Font>,
    Option<worker::Worker>,
    crate::settings::AppSettings,
) {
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
    let settings = match crate::settings::load(dirs) {
        Ok(s) => s,
        Err(e) => {
            if e.kind() == io::ErrorKind::InvalidData {
                let kept = crate::crash::quarantine_broken(&crate::settings::path(dirs));
                logger.warn("run", &format!("设置文件读不出来，{kept}，先用默认值：{e}"));
            } else {
                logger.warn("run", &format!("设置文件读不出来，先用默认值：{e}"));
            }
            crate::settings::AppSettings::default()
        }
    };
    (font, worker, settings)
}
