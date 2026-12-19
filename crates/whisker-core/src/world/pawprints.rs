//! 「踩踩肉垫印」纯内核触发状态机（ID-59）：支持手动与低频高兴/开箱后触发，2.4s 平滑进度推进与全量隐私安全静默门控。

use super::*;

/// 单次「踩踩肉垫印」动画持续时长（毫秒）。
pub const PAWPRINTS_DURATION_MS: u64 = 2_400;
/// 自然触发「踩踩肉垫印」的冷却间隔（毫秒），保持低频不刷屏。
pub const PAWPRINTS_AUTO_COOLDOWN_MS: u64 = 60_000;

/// 供渲染层与控制面读取的只读肉垫印视觉状态快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PawprintsVisualState {
    pub active: bool,
    /// 动画归一化进度（`0.0..=1.0`）。
    pub progress: f32,
    pub facing_left: bool,
    pub warm_pink: bool,
}

/// `World` 内部持有的肉垫印状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct PawprintsState {
    active: bool,
    elapsed_ms: u64,
    facing_left: bool,
    warm_pink: bool,
    last_auto_at: Option<MonoMs>,
    trigger_count: u32,
}

impl PawprintsState {
    pub(super) fn new() -> Self {
        Self {
            active: false,
            elapsed_ms: 0,
            facing_left: false,
            warm_pink: true,
            last_auto_at: None,
            trigger_count: 0,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active
    }

    pub(super) fn trigger_count(&self) -> u32 {
        self.trigger_count
    }
}

impl World {
    /// 当前是否命中「踩踩肉垫印」隐私/安全静默门控（全屏、密码框、遮挡捂眼、开箱、离场、免打扰、拎起）。
    pub(super) fn pawprints_blocked(&self) -> bool {
        self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.do_not_disturb
            || self.behavior.is_held()
    }

    /// 导出只读「踩踩肉垫印」视觉状态快照；命中门控或未激活时即时返回静默状态。
    pub fn pawprints_visual_state(&self, now: MonoMs) -> PawprintsVisualState {
        if !self.pawprints.active || self.pawprints_blocked() {
            return PawprintsVisualState {
                active: false,
                progress: 0.0,
                facing_left: self.behavior.facing_left,
                warm_pink: self.pawprints.warm_pink,
            };
        }
        let extra_ms = now.0.saturating_sub(self.last_tick.0);
        let total_ms = self.pawprints.elapsed_ms.saturating_add(extra_ms);
        if total_ms >= PAWPRINTS_DURATION_MS {
            return PawprintsVisualState {
                active: false,
                progress: 0.0,
                facing_left: self.pawprints.facing_left,
                warm_pink: self.pawprints.warm_pink,
            };
        }
        let progress = (total_ms as f32 / PAWPRINTS_DURATION_MS as f32).clamp(0.0, 1.0);
        PawprintsVisualState {
            active: true,
            progress,
            facing_left: self.pawprints.facing_left,
            warm_pink: self.pawprints.warm_pink,
        }
    }

    /// 累计肉垫印触发次数（供诊断与测试查询）。
    pub fn pawprints_trigger_count(&self) -> u32 {
        self.pawprints.trigger_count()
    }

    /// 安全停止当前肉垫印动画。
    pub(super) fn exit_pawprints_safely(&mut self) {
        self.pawprints.active = false;
        self.pawprints.elapsed_ms = 0;
    }

    /// 处理显式 `Event::Pawprints` 手动触发。
    pub(super) fn handle_pawprints_trigger(&mut self) -> Vec<Effect> {
        if self.pawprints_blocked() {
            self.exit_pawprints_safely();
            return Vec::new();
        }
        self.pawprints.active = true;
        self.pawprints.elapsed_ms = 0;
        self.pawprints.facing_left = self.behavior.facing_left;
        self.pawprints.warm_pink = true;
        self.pawprints.trigger_count = self.pawprints.trigger_count.saturating_add(1);
        vec![Effect::Present]
    }

    /// 高兴互动或开箱结束后的低频自然触发（受冷却与隐私门控保护）。
    pub(super) fn maybe_auto_pawprints(&mut self, now: MonoMs, warm_pink: bool) {
        if self.pawprints.active || self.pawprints_blocked() || self.pomodoro.is_quiet_focus() {
            return;
        }
        let ready = self
            .pawprints
            .last_auto_at
            .is_none_or(|t| now.0.saturating_sub(t.0) >= PAWPRINTS_AUTO_COOLDOWN_MS);
        if !ready {
            return;
        }
        self.pawprints.last_auto_at = Some(now);
        self.pawprints.active = true;
        self.pawprints.elapsed_ms = 0;
        self.pawprints.facing_left = self.behavior.facing_left;
        self.pawprints.warm_pink = warm_pink;
        self.pawprints.trigger_count = self.pawprints.trigger_count.saturating_add(1);
    }

    /// 每拍推进肉垫印时长并在到期或命中门控时安全结束。
    pub(super) fn tick_pawprints(&mut self, dt_ms: u64) {
        if !self.pawprints.active {
            return;
        }
        if self.pawprints_blocked() {
            self.exit_pawprints_safely();
            return;
        }
        self.pawprints.elapsed_ms = self.pawprints.elapsed_ms.saturating_add(dt_ms);
        if self.pawprints.elapsed_ms >= PAWPRINTS_DURATION_MS {
            self.exit_pawprints_safely();
        }
    }
}
