//! 「午间小憩 / 晚安仪式」定时收尾陪伴模式纯内核状态机（ID-81）：支持 3 分钟温柔倒数、归巢蜷睡结束、随时取消与静默红线保护。

use crate::affect::AffectChannel;

use super::*;

/// 收尾仪式默认倒数时长（毫秒）：3 分钟。
pub const WIND_DOWN_DEFAULT_MS: u64 = 180_000;
/// 收尾仪式自定义最小倒数时长（毫秒）。
pub const WIND_DOWN_MIN_MS: u64 = 1_000;
/// 收尾仪式自定义最大倒数时长（毫秒）。
pub const WIND_DOWN_MAX_MS: u64 = 3_600_000;
/// 收尾仪式开场与结束温柔气泡展示时长（毫秒）。
const WIND_DOWN_SPEAK_MS: u64 = 5_500;

pub use crate::event::WindDownKind;

/// 供控制面、菜单与测试读取的只读收尾仪式状态快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindDownStatus {
    /// 未开启收尾仪式。
    Idle,
    /// 正在温柔倒数并引导归巢。
    Counting {
        kind: WindDownKind,
        remaining_ms: u64,
        total_ms: u64,
    },
    /// 倒数结束，已进入安静蜷睡陪伴态。
    Resting { kind: WindDownKind },
}

impl WindDownStatus {
    /// 当前是否处于收尾仪式（倒数中或蜷睡中）。
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Idle)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Counting {
        kind: WindDownKind,
        started_at: MonoMs,
        total_ms: u64,
    },
    Resting {
        kind: WindDownKind,
    },
}

/// `World` 内部持有的定时收尾仪式状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct WindDownState {
    phase: Phase,
    completed_count: u32,
}

impl WindDownState {
    pub(super) fn new() -> Self {
        Self {
            phase: Phase::Idle,
            completed_count: 0,
        }
    }

    fn status(&self, now: MonoMs) -> WindDownStatus {
        match self.phase {
            Phase::Idle => WindDownStatus::Idle,
            Phase::Counting {
                kind,
                started_at,
                total_ms,
            } => {
                let elapsed = now.0.saturating_sub(started_at.0);
                WindDownStatus::Counting {
                    kind,
                    remaining_ms: total_ms.saturating_sub(elapsed),
                    total_ms,
                }
            }
            Phase::Resting { kind } => WindDownStatus::Resting { kind },
        }
    }
}

impl World {
    /// 导出只读收尾仪式状态快照。
    pub fn wind_down_status(&self, now: MonoMs) -> WindDownStatus {
        self.wind_down.status(now)
    }

    /// 累计已完整完成的收尾仪式次数。
    pub fn wind_down_completed_count(&self) -> u32 {
        self.wind_down.completed_count
    }

    /// 是否命中不得主动弹窗发声的静默红线（全屏、密码框、捂眼、免打扰、开箱、离场）。
    fn wind_down_silent(&self) -> bool {
        self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.do_not_disturb
            || self.onboard.is_some()
            || self.depart.is_some()
    }

    /// 是否应安全退让或取消收尾仪式（拖拽、物理态、开箱、离场、密码框、捂眼）。
    fn wind_down_interrupted(&self) -> bool {
        self.behavior.is_held()
            || self.behavior.is_physical()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.perception.password_focus
            || self.cover.is_active()
    }

    /// 开启「午间小憩 / 晚安仪式」；重复开启同一模式保持幂等，不重置剩余时间。
    pub fn start_wind_down(
        &mut self,
        kind: WindDownKind,
        duration_ms: Option<u64>,
        now: MonoMs,
    ) -> Vec<Effect> {
        self.bump_mono(now);
        if self.wind_down_interrupted() {
            return Vec::new();
        }
        match self.wind_down.phase {
            Phase::Counting { kind: cur, .. } | Phase::Resting { kind: cur } if cur == kind => {
                return vec![Effect::Present];
            }
            _ => {}
        }
        let total_ms = duration_ms
            .unwrap_or(WIND_DOWN_DEFAULT_MS)
            .clamp(WIND_DOWN_MIN_MS, WIND_DOWN_MAX_MS);

        self.exit_laser_safely(true);
        self.exit_peek_box_safely();
        self.exit_treat_safely();
        self.exit_yarn_safely();
        self.exit_env_act_safely();
        self.exit_peer_skit_safely();
        self.exit_water_bowl_safely();
        self.exit_breathing_safely();

        self.wind_down.phase = Phase::Counting {
            kind,
            started_at: now,
            total_ms,
        };

        let mut effects = Vec::with_capacity(4);
        if !self.nest_status().placed {
            effects.extend(self.handle_place_nest(None));
        }
        effects.extend(self.handle_nap_in_nest());
        self.affect.apply_impulse(AffectChannel::Joy, 0.08);

        if !self.wind_down_silent() {
            let line = kind.start_line().to_string();
            self.say_with_kind(
                line.clone(),
                crate::behavior::SpeechKind::Passive,
                now,
                WIND_DOWN_SPEAK_MS,
            );
            effects.push(Effect::Speak {
                text: line,
                ms: WIND_DOWN_SPEAK_MS,
                reason: Reason::Flavor(FlavorReason::Yawn),
            });
        }
        effects.push(Effect::Present);
        effects
    }

    /// 取消或提前结束当前收尾仪式，并优雅离窝恢复自由活动。
    pub fn cancel_wind_down(&mut self) -> Vec<Effect> {
        if matches!(self.wind_down.phase, Phase::Idle) {
            return Vec::new();
        }
        self.wind_down.phase = Phase::Idle;
        self.leave_nest_gracefully();
        vec![Effect::Present]
    }

    /// 每拍推进收尾仪式倒数；遇拖拽/退出/隐私门控安全退让，到期后自然进入安静蜷睡态。
    pub(super) fn tick_wind_down(&mut self, now: MonoMs) -> Vec<Effect> {
        if matches!(self.wind_down.phase, Phase::Idle) {
            return Vec::new();
        }
        if self.wind_down_interrupted() {
            return self.cancel_wind_down();
        }
        let Phase::Counting {
            kind,
            started_at,
            total_ms,
        } = self.wind_down.phase
        else {
            return Vec::new();
        };
        let elapsed = now.0.saturating_sub(started_at.0);
        if elapsed < total_ms {
            return Vec::new();
        }

        self.wind_down.phase = Phase::Resting { kind };
        self.wind_down.completed_count = self.wind_down.completed_count.saturating_add(1);

        let mut effects = Vec::with_capacity(4);
        if !self.nest_status().placed {
            effects.extend(self.handle_place_nest(None));
        }
        effects.extend(self.handle_nap_in_nest());
        self.affect.apply_impulse(AffectChannel::Joy, 0.12);

        if !self.wind_down_silent() {
            let line = kind.finish_line().to_string();
            self.say_with_kind(
                line.clone(),
                crate::behavior::SpeechKind::Passive,
                now,
                WIND_DOWN_SPEAK_MS,
            );
            if let Some(snd) = self.try_emit_sound(SoundCue::Purr, 0.55, now) {
                effects.push(snd);
            }
            effects.push(Effect::Speak {
                text: line,
                ms: WIND_DOWN_SPEAK_MS,
                reason: Reason::Flavor(FlavorReason::Yawn),
            });
        }
        effects.push(Effect::Present);
        effects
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
            42,
        )
    }

    #[test]
    fn wind_down_goodnight_counts_down_rests_and_is_idempotent() {
        let mut w = test_world();
        assert_eq!(w.wind_down_status(MonoMs(0)), WindDownStatus::Idle);

        let fx = w.start_wind_down(WindDownKind::Goodnight, None, MonoMs(1_000));
        assert!(fx.iter().any(|e| matches!(e, Effect::Speak { .. })));
        assert_eq!(
            w.wind_down_status(MonoMs(61_000)),
            WindDownStatus::Counting {
                kind: WindDownKind::Goodnight,
                remaining_ms: 120_000,
                total_ms: WIND_DOWN_DEFAULT_MS,
            }
        );

        // 重复启动同一模式幂等，不重置倒数也不重复发话。
        let dup = w.start_wind_down(WindDownKind::Goodnight, Some(5_000), MonoMs(61_000));
        assert!(!dup.iter().any(|e| matches!(e, Effect::Speak { .. })));
        assert_eq!(
            w.wind_down_status(MonoMs(61_000)),
            WindDownStatus::Counting {
                kind: WindDownKind::Goodnight,
                remaining_ms: 120_000,
                total_ms: WIND_DOWN_DEFAULT_MS,
            }
        );

        let done_fx = w.tick(MonoMs(181_000));
        assert!(done_fx.iter().any(|e| matches!(e, Effect::Speak { .. })));
        assert_eq!(
            w.wind_down_status(MonoMs(182_000)),
            WindDownStatus::Resting {
                kind: WindDownKind::Goodnight
            }
        );
        assert_eq!(w.wind_down_completed_count(), 1);
    }

    #[test]
    fn wind_down_midday_nap_supports_cancel_and_respects_quiet_gates() {
        let mut w = test_world();
        w.set_do_not_disturb(true);
        let fx = w.start_wind_down(WindDownKind::MiddayNap, Some(10_000), MonoMs(0));
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::Speak { .. })),
            "免打扰静默期启动不应弹气泡"
        );
        let done_fx = w.tick(MonoMs(10_000));
        assert!(
            !done_fx.iter().any(|e| matches!(e, Effect::Speak { .. })),
            "免打扰静默期结束不应弹气泡"
        );
        assert_eq!(
            w.wind_down_status(MonoMs(10_000)),
            WindDownStatus::Resting {
                kind: WindDownKind::MiddayNap
            }
        );
        assert!(!w.cancel_wind_down().is_empty());
        assert_eq!(w.wind_down_status(MonoMs(10_500)), WindDownStatus::Idle);

        // 密码框聚焦期间启动应安全拒止，倒数期间聚焦应自动退让取消。
        w.set_do_not_disturb(false);
        let _ = w.start_wind_down(WindDownKind::Goodnight, Some(5_000), MonoMs(20_000));
        assert!(w.wind_down_status(MonoMs(20_000)).is_active());
        let _ = w.handle(Event::PasswordFocus {
            focused: true,
            now: MonoMs(21_000),
        });
        assert_eq!(
            w.wind_down_status(MonoMs(21_000)),
            WindDownStatus::Idle,
            "密码框聚焦应立即取消收尾仪式，无需等待下一拍"
        );
    }

    #[test]
    fn wind_down_cancels_on_quit_and_extreme_tick_delta_stays_finite() {
        let mut w = test_world();
        let _ = w.start_wind_down(WindDownKind::Goodnight, Some(60_000), MonoMs(1_000));
        assert!(w.wind_down_status(MonoMs(1_000)).is_active());
        let _ = w.handle(Event::RequestQuit {
            reason: "bye".into(),
            now: MonoMs(2_000),
        });
        assert_eq!(
            w.wind_down_status(MonoMs(2_000)),
            WindDownStatus::Idle,
            "请求离场应立即清理收尾仪式，避免离场期间残留状态"
        );

        let mut w2 = test_world();
        let _ = w2.tick(MonoMs(1_000));
        let _ = w2.tick(MonoMs(u64::MAX));
        let pose = w2.pose(MonoMs(u64::MAX));
        assert!(
            pose.body_dx.is_finite()
                && pose.body_dy.is_finite()
                && pose.body_squash.is_finite()
                && pose.head_dx.is_finite()
        );
    }
}
