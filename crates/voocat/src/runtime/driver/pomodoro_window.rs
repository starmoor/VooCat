//! 番茄钟独立迷你计时浮窗（方案 B）的运行时驱动与极简读数胶囊（方案 A）纯映射辅助。

use std::{
    collections::HashMap,
    io,
    sync::{Mutex, OnceLock},
};

#[cfg(any(windows, test))]
use whisker_core::event::Event;
#[cfg(any(windows, test))]
use whisker_core::pomodoro::PomodoroCommand;
use whisker_core::{
    gaze::CoverPhase,
    pomodoro::{PomodoroPhase, PomodoroStatus},
    time::MonoMs,
    world::World,
};
use whisker_render::scene::{PomodoroCapsulePhase, PomodoroCapsuleSpec};

use super::App;

/// 迷你浮窗每秒节流刷新间隔（毫秒）。
const MINI_REFRESH_MS: u64 = 1_000;

#[derive(Debug, Default)]
struct MiniWindowRuntime {
    open: bool,
    last_push_mono: Option<MonoMs>,
    last_key: Option<(PomodoroPhase, u32, bool)>,
}

fn mini_states() -> &'static Mutex<HashMap<String, MiniWindowRuntime>> {
    static STATES: OnceLock<Mutex<HashMap<String, MiniWindowRuntime>>> = OnceLock::new();
    STATES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 消费 `World::pomodoro_status(now)`，映射为极简读数胶囊（空闲或静默门控下返回 `None`）。
pub(in crate::runtime) fn pomodoro_capsule_from_world(
    world: &World,
    now: MonoMs,
    dark_mode: bool,
) -> Option<PomodoroCapsuleSpec> {
    if world.do_not_disturb()
        || world.cover_phase() != CoverPhase::Off
        || world.perception().password_focus
    {
        return None;
    }
    pomodoro_capsule_from_status(&world.pomodoro_status(now), dark_mode)
}

/// 将 `PomodoroStatus` 映射为 `PomodoroCapsuleSpec`（空闲保持 `None` 零像素影响）。
pub(in crate::runtime) fn pomodoro_capsule_from_status(
    status: &PomodoroStatus,
    dark_mode: bool,
) -> Option<PomodoroCapsuleSpec> {
    let (phase, total_ms) = match status.phase {
        PomodoroPhase::Idle => return None,
        PomodoroPhase::Focus => (PomodoroCapsulePhase::Focus, status.config.focus_ms()),
        PomodoroPhase::Break => (PomodoroCapsulePhase::ShortBreak, status.config.break_ms()),
    };
    if total_ms == 0 {
        return None;
    }
    let progress =
        (total_ms.saturating_sub(status.remaining_ms) as f32 / total_ms as f32).clamp(0.0, 1.0);
    let secs = (status.remaining_ms.saturating_add(999) / 1000) as u32;
    Some(
        PomodoroCapsuleSpec::new(phase, secs, progress)
            .with_paused(status.paused)
            .with_dark_mode(dark_mode),
    )
}

/// 将内核 `PomodoroStatus` 映射为迷你浮窗展示用的 `(剩余秒数, 完成千分比, 阶段文案)`。
pub(in crate::runtime) fn mini_snapshot_fields(
    status: &PomodoroStatus,
) -> (u32, u16, &'static str) {
    let (total_ms, label) = match status.phase {
        PomodoroPhase::Idle => return (0, 0, "番茄钟空闲"),
        PomodoroPhase::Focus => (
            status.config.focus_ms(),
            if status.paused {
                "已暂停"
            } else {
                "专注中"
            },
        ),
        PomodoroPhase::Break => (
            status.config.break_ms(),
            if status.paused {
                "已暂停"
            } else {
                "休息中"
            },
        ),
    };
    let secs = (status.remaining_ms.saturating_add(999) / 1000) as u32;
    let permille = if total_ms == 0 {
        0
    } else {
        ((total_ms.saturating_sub(status.remaining_ms) as u128 * 1000) / total_ms as u128).min(1000)
            as u16
    };
    (secs, permille, label)
}

#[cfg(windows)]
fn to_platform_snapshot(
    status: &PomodoroStatus,
) -> whisker_platform_win::pomodoro_mini_window::MiniPomodoroSnapshot {
    use whisker_platform_win::pomodoro_mini_window::{MiniPomodoroPhase, MiniPomodoroSnapshot};
    let (remaining_secs, progress_permille, _) = mini_snapshot_fields(status);
    let phase = match status.phase {
        PomodoroPhase::Idle => MiniPomodoroPhase::Idle,
        PomodoroPhase::Focus => MiniPomodoroPhase::Focus,
        PomodoroPhase::Break => MiniPomodoroPhase::Break,
    };
    MiniPomodoroSnapshot {
        phase,
        remaining_secs,
        progress_permille,
        paused: status.paused,
    }
}

impl App {
    /// 查询当前实例的独立迷你计时浮窗是否已开启。
    pub(in crate::runtime) fn is_pomodoro_mini_open(&self) -> bool {
        #[cfg(windows)]
        {
            whisker_platform_win::pomodoro_mini_window::is_open()
        }
        #[cfg(not(windows))]
        {
            let map = mini_states().lock().unwrap_or_else(|e| e.into_inner());
            map.get(&self.id).is_some_and(|s| s.open)
        }
    }

    /// 右键菜单切换「迷你计时浮窗」开关。
    pub(in crate::runtime) fn toggle_pomodoro_mini_window(&mut self, now: MonoMs) {
        if self.is_pomodoro_mini_open() {
            self.close_pomodoro_mini_window();
            self.say_menu_note("已关闭迷你计时浮窗".to_string(), now, 2200);
        } else {
            let status = self.world.pomodoro_status(now);
            let (secs, _, _) = mini_snapshot_fields(&status);
            {
                let mut map = mini_states().lock().unwrap_or_else(|e| e.into_inner());
                let st = map.entry(self.id.clone()).or_default();
                st.open = true;
                st.last_push_mono = Some(now);
                st.last_key = Some((status.phase, secs, status.paused));
            }
            #[cfg(windows)]
            whisker_platform_win::pomodoro_mini_window::open_or_update(to_platform_snapshot(
                &status,
            ));
            self.say_menu_note("已开启迷你计时浮窗，可拖动置顶".to_string(), now, 2600);
        }
    }

    /// 关闭迷你计时浮窗并清理运行时标记（退出时亦会调用）。
    pub(in crate::runtime) fn close_pomodoro_mini_window(&self) {
        let mut map = mini_states().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(st) = map.get_mut(&self.id) {
            st.open = false;
            st.last_key = None;
            st.last_push_mono = None;
        }
        #[cfg(windows)]
        whisker_platform_win::pomodoro_mini_window::close();
    }

    /// 在主循环节流轮询迷你浮窗回传动作，并按 1Hz 或状态变化刷新浮窗读数。
    pub(in crate::runtime) fn poll_pomodoro_mini_window(&mut self, now: MonoMs) -> io::Result<()> {
        #[cfg(windows)]
        {
            use whisker_platform_win::pomodoro_mini_window::MiniPomodoroAction;
            for action in whisker_platform_win::pomodoro_mini_window::drain_actions() {
                self.world.note_mono(now);
                match action {
                    MiniPomodoroAction::TogglePause => {
                        let st = self.world.pomodoro_status(now);
                        let cmd = match st.phase {
                            PomodoroPhase::Idle => {
                                PomodoroCommand::Start(self.settings.pomodoro_config())
                            }
                            _ if st.paused => PomodoroCommand::Resume,
                            _ => PomodoroCommand::Pause,
                        };
                        self.feed(vec![Event::Pomodoro(cmd)])?;
                        self.sync_ambient_audio();
                    }
                    MiniPomodoroAction::Skip => {
                        self.feed(vec![Event::Pomodoro(PomodoroCommand::Skip)])?;
                        self.sync_ambient_audio();
                    }
                    MiniPomodoroAction::Stop => {
                        self.feed(vec![Event::Pomodoro(PomodoroCommand::Stop)])?;
                        self.sync_ambient_audio();
                    }
                    MiniPomodoroAction::Closed => {
                        let mut map = mini_states().lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(st) = map.get_mut(&self.id) {
                            st.open = false;
                            st.last_key = None;
                        }
                    }
                }
            }
        }
        if !self.is_pomodoro_mini_open() {
            return Ok(());
        }
        let status = self.world.pomodoro_status(now);
        let (secs, _, _) = mini_snapshot_fields(&status);
        let key = (status.phase, secs, status.paused);
        let should_push = {
            let mut map = mini_states().lock().unwrap_or_else(|e| e.into_inner());
            let st = map.entry(self.id.clone()).or_default();
            let changed = st.last_key != Some(key);
            let due = st
                .last_push_mono
                .is_none_or(|prev| now.0.saturating_sub(prev.0) >= MINI_REFRESH_MS);
            if changed || due {
                st.last_key = Some(key);
                st.last_push_mono = Some(now);
                true
            } else {
                false
            }
        };
        if should_push {
            #[cfg(windows)]
            whisker_platform_win::pomodoro_mini_window::open_or_update(to_platform_snapshot(
                &status,
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whisker_core::{
        geom::{Point, Rect},
        pomodoro::{Pomodoro, PomodoroConfig},
    };

    #[test]
    fn pomodoro_capsule_and_mini_fields_map_states_and_quiet_gates() {
        let cfg = PomodoroConfig::new(25, 5);
        let mut pomo = Pomodoro::new();
        let idle = pomo.status(MonoMs(0));
        assert_eq!(pomodoro_capsule_from_status(&idle, false), None);
        assert_eq!(mini_snapshot_fields(&idle), (0, 0, "番茄钟空闲"));

        pomo.start(cfg, MonoMs(0));
        let focus = pomo.status(MonoMs(10 * 60_000));
        let spec = pomodoro_capsule_from_status(&focus, true).expect("专注态应输出胶囊");
        assert_eq!(spec.phase, PomodoroCapsulePhase::Focus);
        assert_eq!(spec.remaining_secs, 900);
        assert!((spec.progress - 0.4).abs() < 1e-4);
        assert!(!spec.paused);
        assert!(spec.dark_mode);
        assert_eq!(mini_snapshot_fields(&focus), (900, 400, "专注中"));

        assert!(pomo.pause(MonoMs(10 * 60_000)));
        let paused = pomo.status(MonoMs(12 * 60_000));
        assert!(
            pomodoro_capsule_from_status(&paused, false)
                .expect("暂停态应保留胶囊")
                .paused
        );
        assert_eq!(mini_snapshot_fields(&paused), (900, 400, "已暂停"));

        assert!(pomo.resume(MonoMs(12 * 60_000)));
        pomo.skip(MonoMs(12 * 60_000));
        let brk = pomo.status(MonoMs(12 * 60_000));
        let bspec = pomodoro_capsule_from_status(&brk, false).expect("休息态应输出胶囊");
        assert_eq!(bspec.phase, PomodoroCapsulePhase::ShortBreak);
        assert_eq!(bspec.remaining_secs, 300);
        assert_eq!(mini_snapshot_fields(&brk), (300, 0, "休息中"));

        let mut w = World::new(
            Point::new(0, 0),
            Point::new(192, 288),
            Rect::new(0, 0, 1920, 1080),
            7,
        );
        w.handle(Event::Pomodoro(PomodoroCommand::Start(cfg)));
        assert!(pomodoro_capsule_from_world(&w, MonoMs(0), false).is_some());
        w.set_do_not_disturb(true);
        assert!(pomodoro_capsule_from_world(&w, MonoMs(0), false).is_none());
    }
}
