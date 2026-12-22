//! 照顾仪式感与无弹窗馋嘴轻量信号纯内核状态机（ID-88）：支持抖水甩毛、擦身短动作及温和饥饿阈值下的低频望饭提示，并严守静默与隐私红线。

use super::*;

/// 「抖水甩毛」仪式动作时长（毫秒）。
pub const RITUAL_BATH_SHAKE_MS: u64 = 1_800;
/// 「擦身」仪式动作时长（毫秒）。
pub const RITUAL_TOWEL_RUB_MS: u64 = 2_400;
/// 「蹭碗馋嘴望饭」无弹窗轻量信号时长（毫秒）。
pub const RITUAL_CRAVING_PEEK_MS: u64 = 3_200;
/// 触发 `CravingPeek` 的温和饥饿阈值（0..=100，越大越饿）。
pub const RITUAL_CRAVING_HUNGER_THRESHOLD: f32 = 60.0;
/// 达到饥饿阈值后需保持清醒闲置多久才偶发一次 `CravingPeek`（毫秒）。
pub const RITUAL_CRAVING_IDLE_TRIGGER_MS: u64 = 15_000;
/// 两次 `CravingPeek` 之间的最小长冷却间隔（毫秒）。
pub const RITUAL_CRAVING_COOLDOWN_MS: u64 = 90_000;

/// 照顾仪式感与馋嘴轻量信号种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RitualCueKind {
    /// 抖水甩毛短动作。
    BathShake,
    /// 毛巾擦身短动作。
    TowelRub,
    /// 久未喂食时蹭碗馋嘴望饭（无弹窗轻信号）。
    CravingPeek,
}

impl RitualCueKind {
    /// 稳定协议字符串标签（`bath_shake|towel_rub|craving_peek`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BathShake => "bath_shake",
            Self::TowelRub => "towel_rub",
            Self::CravingPeek => "craving_peek",
        }
    }

    /// 该轻量信号的标准播放时长（毫秒）。
    pub const fn duration_ms(self) -> u64 {
        match self {
            Self::BathShake => RITUAL_BATH_SHAKE_MS,
            Self::TowelRub => RITUAL_TOWEL_RUB_MS,
            Self::CravingPeek => RITUAL_CRAVING_PEEK_MS,
        }
    }
}

/// 供渲染层、音频层与控制面读取的只读仪式信号快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RitualCueSnapshot {
    pub kind: RitualCueKind,
    /// 归一化播放相位（`0.0..=1.0`）。
    pub phase: f32,
    /// 可见度/动作权重包络（`0.0..=1.0`）。
    pub intensity: f32,
}

#[derive(Debug, Clone, Copy)]
struct ActiveCue {
    kind: RitualCueKind,
    elapsed_ms: u64,
}

/// `World` 内部持有的照顾仪式感状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone, Default)]
pub(super) struct RitualCueState {
    active: Option<ActiveCue>,
    craving_idle_ms: u64,
    craving_cooldown_until: Option<MonoMs>,
}

impl RitualCueState {
    pub(super) fn new() -> Self {
        Self::default()
    }

    fn snapshot(&self) -> Option<RitualCueSnapshot> {
        let cur = self.active?;
        let dur = cur.kind.duration_ms().max(1);
        let phase = (cur.elapsed_ms as f32 / dur as f32).clamp(0.0, 1.0);
        let intensity = if phase < 0.12 {
            (phase / 0.12).clamp(0.0, 1.0)
        } else if phase > 0.85 {
            ((1.0 - phase) / 0.15).clamp(0.0, 1.0)
        } else {
            1.0
        };
        Some(RitualCueSnapshot {
            kind: cur.kind,
            phase,
            intensity,
        })
    }
}

impl World {
    /// 是否命中禁止仪式/馋嘴信号的静默、隐私或拖拽/物理门控。
    pub(super) fn ritual_cue_blocked(&self) -> bool {
        self.do_not_disturb
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.is_held()
            || self.behavior.is_physical()
    }

    /// 导出只读照顾仪式感与馋嘴轻量信号快照；门控命中时即时返回 `None`。
    pub fn ritual_cue_snapshot(&self) -> Option<RitualCueSnapshot> {
        if self.ritual_cue_blocked() {
            return None;
        }
        self.ritual_cue.snapshot()
    }

    /// 显式触发指定照顾仪式短动作；门控命中时拒绝并返回 `false`。
    pub fn start_ritual_cue(&mut self, kind: RitualCueKind, now: MonoMs) -> bool {
        self.bump_mono(now);
        if self.ritual_cue_blocked() {
            return false;
        }
        self.ritual_cue.active = Some(ActiveCue {
            kind,
            elapsed_ms: 0,
        });
        if kind == RitualCueKind::CravingPeek {
            self.ritual_cue.craving_idle_ms = 0;
        }
        true
    }

    /// 立即清空当前照顾仪式信号。
    pub fn clear_ritual_cue(&mut self) {
        self.ritual_cue.active = None;
        self.ritual_cue.craving_idle_ms = 0;
    }

    /// 每拍推进仪式短动作相位与低频 `CravingPeek` 馋嘴望饭检测。
    pub(super) fn tick_ritual_cue(&mut self, now: MonoMs, dt_ms: u64) {
        if self.ritual_cue_blocked() {
            self.clear_ritual_cue();
            return;
        }

        if let Some(mut cur) = self.ritual_cue.active {
            let next = cur.elapsed_ms.saturating_add(dt_ms);
            if next >= cur.kind.duration_ms() {
                self.ritual_cue.active = None;
                if cur.kind == RitualCueKind::CravingPeek {
                    self.ritual_cue.craving_cooldown_until =
                        Some(MonoMs(now.0.saturating_add(RITUAL_CRAVING_COOLDOWN_MS)));
                    self.ritual_cue.craving_idle_ms = 0;
                }
            } else {
                cur.elapsed_ms = next;
                self.ritual_cue.active = Some(cur);
            }
            return;
        }

        let calm_hungry = self.behavior.current == Behavior::Idle
            && !self.pomodoro.is_quiet_focus()
            && self.stats.needs().hunger >= RITUAL_CRAVING_HUNGER_THRESHOLD
            && self
                .ritual_cue
                .craving_cooldown_until
                .is_none_or(|until| now.0 >= until.0);

        if calm_hungry {
            self.ritual_cue.craving_idle_ms = self.ritual_cue.craving_idle_ms.saturating_add(dt_ms);
            if self.ritual_cue.craving_idle_ms >= RITUAL_CRAVING_IDLE_TRIGGER_MS {
                self.ritual_cue.active = Some(ActiveCue {
                    kind: RitualCueKind::CravingPeek,
                    elapsed_ms: 0,
                });
                self.ritual_cue.craving_idle_ms = 0;
            }
        } else {
            self.ritual_cue.craving_idle_ms = 0;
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
            33,
        )
    }

    #[test]
    fn bath_shake_and_towel_rub_advance_phase_and_auto_finish() {
        let mut w = test_world();
        assert!(w.ritual_cue_snapshot().is_none());

        assert!(w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(0)));
        w.tick_ritual_cue(MonoMs(900), 900);
        let mid = w.ritual_cue_snapshot().expect("抖水甩毛进行中应有快照");
        assert_eq!(mid.kind, RitualCueKind::BathShake);
        assert!((mid.phase - 0.5).abs() < 1e-4);
        assert!((mid.intensity - 1.0).abs() < 1e-4);

        w.tick_ritual_cue(MonoMs(RITUAL_BATH_SHAKE_MS), RITUAL_BATH_SHAKE_MS);
        assert!(w.ritual_cue_snapshot().is_none());

        assert!(w.start_ritual_cue(RitualCueKind::TowelRub, MonoMs(2_000)));
        w.tick_ritual_cue(MonoMs(3_200), 1_200);
        assert_eq!(
            w.ritual_cue_snapshot().map(|s| s.kind),
            Some(RitualCueKind::TowelRub)
        );
        w.tick_ritual_cue(MonoMs(5_000), 1_800);
        assert!(w.ritual_cue_snapshot().is_none());
    }

    #[test]
    fn craving_peek_triggers_on_gentle_hunger_threshold_and_cools_down() {
        let mut w = test_world();
        let mut needs = w.stats.needs();
        needs.hunger = RITUAL_CRAVING_HUNGER_THRESHOLD + 5.0;
        w.stats.restore_needs(needs);

        w.tick_ritual_cue(MonoMs(10_000), 10_000);
        assert!(w.ritual_cue_snapshot().is_none());

        w.tick_ritual_cue(MonoMs(15_000), 5_000);
        assert_eq!(
            w.ritual_cue_snapshot().map(|s| s.kind),
            Some(RitualCueKind::CravingPeek)
        );

        // 结束后进入长冷却期，不刷屏。
        w.tick_ritual_cue(MonoMs(19_000), RITUAL_CRAVING_PEEK_MS + 1_000);
        assert!(w.ritual_cue_snapshot().is_none());
        w.tick_ritual_cue(MonoMs(60_000), 41_000);
        assert!(w.ritual_cue_snapshot().is_none());

        // 冷却结束后若仍饥饿且闲置，可再次偶发。
        w.tick_ritual_cue(
            MonoMs(19_000 + RITUAL_CRAVING_COOLDOWN_MS + RITUAL_CRAVING_IDLE_TRIGGER_MS),
            RITUAL_CRAVING_IDLE_TRIGGER_MS + 50_000,
        );
        assert_eq!(
            w.ritual_cue_snapshot().map(|s| s.kind),
            Some(RitualCueKind::CravingPeek)
        );
    }

    #[test]
    fn ritual_cue_suppresses_on_dnd_password_focus_and_drag() {
        let mut w = test_world();
        w.set_do_not_disturb(true);
        assert!(!w.start_ritual_cue(RitualCueKind::BathShake, MonoMs(0)));
        assert!(w.ritual_cue_snapshot().is_none());

        w.set_do_not_disturb(false);
        assert!(w.start_ritual_cue(RitualCueKind::TowelRub, MonoMs(100)));
        let _ = w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(200),
        });
        assert!(w.ritual_cue_snapshot().is_none());

        let mut w2 = test_world();
        assert!(w2.start_ritual_cue(RitualCueKind::BathShake, MonoMs(0)));
        let _ = w2.handle(Event::DragStart {
            pos: Point::new(150, 850),
        });
        assert!(w2.ritual_cue_snapshot().is_none());
    }
}
