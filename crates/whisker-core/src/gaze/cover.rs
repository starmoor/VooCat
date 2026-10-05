//! 输密码时的双爪捂眼、爪缝偷瞄与放爪状态机。

use crate::time::MonoMs;

/// 抬爪捂眼的过渡时长，毫秒。
pub(super) const COVER_RAISE_MS: u64 = 180;
/// 密码框失焦后从爪缝偷瞄的时长，毫秒。
pub(super) const PEEK_DURATION_MS: u64 = 900;
/// 偷瞄完放下爪子的时长，毫秒。
pub(super) const LOWER_DURATION_MS: u64 = 260;

/// 输密码捂眼的阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoverPhase {
    /// 正常，没捂眼。
    #[default]
    Off,
    /// 密码框聚焦中，双前爪捂住眼睛。
    Covering,
    /// 密码框失焦，从爪缝里偷瞄一眼。
    Peeking,
    /// 偷瞄完放下爪子。
    Lowering,
}

impl CoverPhase {
    pub fn label(self) -> &'static str {
        match self {
            CoverPhase::Off => "正常",
            CoverPhase::Covering => "捂眼",
            CoverPhase::Peeking => "偷瞄",
            CoverPhase::Lowering => "放下爪子",
        }
    }
}

/// 输密码捂眼状态机。
#[derive(Debug, Clone, Default)]
pub struct EyeCover {
    phase: CoverPhase,
    started: MonoMs,
    until: MonoMs,
    /// 进入 `Covering` 时的起始捂眼程度，避免偷瞄或放爪途中再次聚焦密码框时前爪闪回底部。
    from_cover: f32,
    raise_ms: u64,
}

impl EyeCover {
    pub fn new() -> EyeCover {
        EyeCover::default()
    }

    pub fn phase(&self) -> CoverPhase {
        self.phase
    }

    /// 是否正处于捂眼、偷瞄或放下爪子的过程里。期间暂停活动与说话。
    pub fn is_active(&self) -> bool {
        self.phase != CoverPhase::Off
    }

    /// 是否正双爪捂着眼（注视暂停）。
    pub fn is_covering(&self) -> bool {
        self.phase == CoverPhase::Covering
    }

    /// 是否需要高帧率播放抬爪、偷瞄或放爪过渡。
    pub fn is_animating(&self, now: MonoMs) -> bool {
        match self.phase {
            CoverPhase::Off => false,
            CoverPhase::Covering => now.0.saturating_sub(self.started.0) < self.raise_ms,
            CoverPhase::Peeking | CoverPhase::Lowering => true,
        }
    }

    /// 收到密码框焦点变化。返回 `true` 表示刚刚从正常状态进入捂眼，调用方应停下当前活动并收起气泡。
    /// `suppressed` 为真（睡觉、被拎起、下落）时忽略重新抬爪（含 `Peeking`/`Lowering` 阶段）。
    pub fn set_password_focus(&mut self, focused: bool, suppressed: bool, now: MonoMs) -> bool {
        if focused {
            if suppressed {
                return false;
            }
            let newly_entered = self.phase == CoverPhase::Off;
            if self.phase != CoverPhase::Covering {
                let start_cover = self.pose_values(now).0;
                let remaining = (1.0 - start_cover).clamp(0.15, 1.0);
                self.from_cover = start_cover;
                self.raise_ms = ((COVER_RAISE_MS as f32 * remaining).round() as u64).max(1);
                self.phase = CoverPhase::Covering;
                self.started = now;
                self.until = now;
            }
            newly_entered
        } else {
            if self.phase == CoverPhase::Covering {
                self.phase = CoverPhase::Peeking;
                self.started = now;
                self.until = MonoMs(now.0.saturating_add(PEEK_DURATION_MS));
            }
            false
        }
    }

    /// 推进偷瞄与放下爪子的定时阶段。
    pub fn tick(&mut self, now: MonoMs) {
        match self.phase {
            CoverPhase::Peeking if now >= self.until => {
                self.phase = CoverPhase::Lowering;
                self.started = now;
                self.until = MonoMs(now.0.saturating_add(LOWER_DURATION_MS));
            }
            CoverPhase::Lowering if now >= self.until => {
                self.phase = CoverPhase::Off;
            }
            _ => {}
        }
    }

    /// 这一刻姿态里的 `(cover_eyes, cover_peek)`，各取 0 到 1。
    pub fn pose_values(&self, now: MonoMs) -> (f32, f32) {
        match self.phase {
            CoverPhase::Off => (0.0, 0.0),
            CoverPhase::Covering => {
                let span = self.raise_ms.max(1) as f32;
                let t = (now.0.saturating_sub(self.started.0) as f32 / span).clamp(0.0, 1.0);
                (self.from_cover + (1.0 - self.from_cover) * t, 0.0)
            }
            CoverPhase::Peeking => (0.68, 1.0),
            CoverPhase::Lowering => {
                let t = (now.0.saturating_sub(self.started.0) as f32 / LOWER_DURATION_MS as f32)
                    .clamp(0.0, 1.0);
                (0.68 * (1.0 - t), 1.0 - t)
            }
        }
    }
}
