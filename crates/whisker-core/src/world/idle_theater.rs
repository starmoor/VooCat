//! 趣味闲置微剧场纯内核触发状态机（ID-87）：在安静睡眠态周期性吹出鼻尖泡泡，在清醒闲置久歇时低频偶发盘旋小飞虫，并严格服从全部静默与隐私门控。

use super::*;

/// 打呼噜吹泡泡单周期时长（毫秒）。
pub const IDLE_THEATER_SLEEP_PERIOD_MS: u64 = 4_200;
/// 清醒闲置多久后允许偶发一次盘旋小飞虫（毫秒）。
pub const IDLE_THEATER_BUG_IDLE_TRIGGER_MS: u64 = 20_000;
/// 单次盘旋小飞虫微剧场持续时长（毫秒）。
pub const IDLE_THEATER_BUG_DURATION_MS: u64 = 6_500;
/// 两次盘旋小飞虫之间的最小冷却间隔（毫秒）。
pub const IDLE_THEATER_BUG_COOLDOWN_MS: u64 = 45_000;

/// 纯内核闲置微剧场种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorldIdleTheaterKind {
    /// 安静睡眠/打盹/收尾休息时的鼻尖吹泡泡。
    SleepBubble,
    /// 清醒闲置时的短暂 8 字盘旋小飞虫。
    TinyBug,
}

/// 供渲染叠层与控制面读取的只读微剧场快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldIdleTheater {
    pub kind: WorldIdleTheaterKind,
    /// 归一化周期相位（`[0.0, 1.0)`）。
    pub phase: f32,
    /// 可见度强度（`0.0..=1.0`）。
    pub intensity: f32,
}

/// `World` 内部持有的闲置微剧场状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone, Default)]
pub(super) struct IdleTheaterState {
    active: Option<WorldIdleTheater>,
    sleep_elapsed_ms: u64,
    idle_ms: u64,
    bug_elapsed_ms: Option<u64>,
    bug_cooldown_until: Option<MonoMs>,
}

impl IdleTheaterState {
    pub(super) fn new() -> Self {
        Self::default()
    }

    fn clear_active(&mut self) {
        self.active = None;
        self.bug_elapsed_ms = None;
    }
}

impl World {
    /// 是否命中禁止微剧场的隐私、静默或拖拽/物理门控。
    pub(super) fn idle_theater_blocked(&self) -> bool {
        self.do_not_disturb
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.is_held()
            || self.behavior.is_physical()
    }

    /// 当前是否处于安静睡眠、猫窝蜷睡或收尾休息态。
    fn idle_theater_sleeping(&self, now: MonoMs) -> bool {
        self.behavior.current == Behavior::Sleep
            || self.nest_occupied()
            || matches!(self.wind_down_status(now), WindDownStatus::Resting { .. })
    }

    /// 当前是否处于可偶发小飞虫的清醒闲置态（无强互动、无专注静默）。
    fn idle_theater_calm_awake(&self) -> bool {
        self.behavior.current == Behavior::Idle
            && !self.pomodoro.is_quiet_focus()
            && !self.laser_active()
            && !self.peek_box_active()
            && !self.treat_active()
            && !self.yarn_active()
            && !self.sunbath_active()
            && !self.scratch_break_active()
            && !self.nest_occupied()
            && !self.breathing_snapshot().active
    }

    /// 导出只读微剧场快照；门控命中时即时返回 `None`。
    pub fn idle_theater_snapshot(&self) -> Option<WorldIdleTheater> {
        if self.idle_theater_blocked() {
            return None;
        }
        self.idle_theater.active
    }

    /// 每拍推进闲置微剧场状态机。
    pub(super) fn tick_idle_theater(&mut self, now: MonoMs, dt_ms: u64) {
        if self.idle_theater_blocked() {
            self.idle_theater.clear_active();
            self.idle_theater.sleep_elapsed_ms = 0;
            self.idle_theater.idle_ms = 0;
            return;
        }

        if self.idle_theater_sleeping(now) {
            self.idle_theater.idle_ms = 0;
            self.idle_theater.bug_elapsed_ms = None;
            self.idle_theater.sleep_elapsed_ms =
                self.idle_theater.sleep_elapsed_ms.saturating_add(dt_ms)
                    % IDLE_THEATER_SLEEP_PERIOD_MS;
            let phase =
                self.idle_theater.sleep_elapsed_ms as f32 / IDLE_THEATER_SLEEP_PERIOD_MS as f32;
            self.idle_theater.active = Some(WorldIdleTheater {
                kind: WorldIdleTheaterKind::SleepBubble,
                phase,
                intensity: 1.0,
            });
            return;
        }

        self.idle_theater.sleep_elapsed_ms = 0;
        if !self.idle_theater_calm_awake() {
            self.idle_theater.clear_active();
            self.idle_theater.idle_ms = 0;
            return;
        }

        if let Some(elapsed) = self.idle_theater.bug_elapsed_ms {
            let next = elapsed.saturating_add(dt_ms);
            if next >= IDLE_THEATER_BUG_DURATION_MS {
                self.idle_theater.clear_active();
                self.idle_theater.idle_ms = 0;
                self.idle_theater.bug_cooldown_until =
                    Some(MonoMs(now.0.saturating_add(IDLE_THEATER_BUG_COOLDOWN_MS)));
            } else {
                self.idle_theater.bug_elapsed_ms = Some(next);
                let phase = next as f32 / IDLE_THEATER_BUG_DURATION_MS as f32;
                let intensity = if phase < 0.10 {
                    (phase / 0.10).clamp(0.0, 1.0)
                } else if phase > 0.88 {
                    ((1.0 - phase) / 0.12).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                self.idle_theater.active = Some(WorldIdleTheater {
                    kind: WorldIdleTheaterKind::TinyBug,
                    phase,
                    intensity,
                });
            }
            return;
        }

        self.idle_theater.active = None;
        let cooling = self
            .idle_theater
            .bug_cooldown_until
            .is_some_and(|until| now.0 < until.0);
        if cooling {
            self.idle_theater.idle_ms = 0;
            return;
        }

        self.idle_theater.idle_ms = self.idle_theater.idle_ms.saturating_add(dt_ms);
        if self.idle_theater.idle_ms >= IDLE_THEATER_BUG_IDLE_TRIGGER_MS {
            self.idle_theater.bug_elapsed_ms = Some(0);
            self.idle_theater.active = Some(WorldIdleTheater {
                kind: WorldIdleTheaterKind::TinyBug,
                phase: 0.0,
                intensity: 0.05,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_world() -> World {
        World::new(
            Point::new(100, 792),
            Point::new(192, 288),
            Rect::new(0, 0, 1920, 1080),
            77,
        )
    }

    #[test]
    fn sleep_bubble_triggers_in_resting_state_and_suppresses_on_gates() {
        let mut w = test_world();
        let _ = w.start_wind_down(WindDownKind::Goodnight, Some(2_000), MonoMs(0));
        // 尚未结束倒数，处于 Counting，不触发吹泡泡。
        let _ = w.tick(MonoMs(500));
        assert!(w.idle_theater_snapshot().is_none());

        // 到期进入 Resting，吹泡泡应立即可见并随时间推进相位。
        let _ = w.tick(MonoMs(2_100));
        let s1 = w.idle_theater_snapshot().expect("休息态应触发 SleepBubble");
        assert_eq!(s1.kind, WorldIdleTheaterKind::SleepBubble);
        w.tick_idle_theater(MonoMs(3_100), 1_000);
        let s2 = w.idle_theater_snapshot().expect("相位推进期间保持可见");
        assert!(s2.phase > s1.phase);

        // 免打扰与密码框门控必须强制抑制。
        w.set_do_not_disturb(true);
        assert!(w.idle_theater_snapshot().is_none());
        w.set_do_not_disturb(false);
        let _ = w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(2_600),
        });
        assert!(w.idle_theater_snapshot().is_none());
    }

    #[test]
    fn tiny_bug_triggers_after_idle_advances_phase_and_cools_down() {
        let mut w = test_world();
        w.tick_idle_theater(MonoMs(10_000), 10_000);
        assert!(w.idle_theater_snapshot().is_none());

        w.tick_idle_theater(MonoMs(20_000), 10_000);
        let start = w.idle_theater_snapshot().expect("闲置满阈值应触发 TinyBug");
        assert_eq!(start.kind, WorldIdleTheaterKind::TinyBug);

        w.tick_idle_theater(MonoMs(22_000), 2_000);
        let mid = w.idle_theater_snapshot().expect("飞行中段应保持可见");
        assert!(mid.phase > 0.25 && mid.phase < 0.40);
        assert!((mid.intensity - 1.0).abs() < 1e-4);

        // 结束后进入冷却期，短期内不再重复触发。
        w.tick_idle_theater(MonoMs(27_000), 5_000);
        assert!(w.idle_theater_snapshot().is_none());
        w.tick_idle_theater(MonoMs(50_000), 23_000);
        assert!(w.idle_theater_snapshot().is_none());

        // 冷却期结束后再次满足闲置阈值可重新触发。
        w.tick_idle_theater(MonoMs(72_000), 22_000);
        assert_eq!(
            w.idle_theater_snapshot().map(|s| s.kind),
            Some(WorldIdleTheaterKind::TinyBug)
        );

        // 拖拽拎起期间必须强制抑制。
        let _ = w.handle(Event::DragStart {
            pos: Point::new(150, 850),
        });
        assert!(w.idle_theater_snapshot().is_none());
    }
}
