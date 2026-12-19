//! 「每日猫步计步器与窗顶跳跃里程碑」纯内核状态机（ID-64）：按自主漫步/追逐真实水平位移累计今日步数与里程、记录跳上窗顶次数，跨本地自然日自动翻篇清零且对时间倒退与极端坐标安全。

use crate::time::LocalDay;

use super::*;

/// 每累计多少逻辑像素水平位移记为 1 步。
pub const PEDOMETER_PX_PER_STEP: f64 = 14.0;
/// 单拍判定为瞬移而非步行/追逐的逻辑水平位移上限（逻辑像素）。
pub const PEDOMETER_MAX_STEP_DX_PX: f64 = 480.0;

/// 供控制面与测试读取的只读每日猫步计步器快照。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PedometerSnapshot {
    pub steps_today: u32,
    pub window_jumps_today: u32,
    pub distance_px_today: u32,
}

/// `World` 内部持有的每日猫步计步器状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone, Default)]
pub(super) struct PedometerState {
    day: Option<LocalDay>,
    steps_today: u32,
    window_jumps_today: u32,
    distance_px_today: u32,
    step_remainder_px: f64,
    dist_remainder_px: f64,
}

impl PedometerState {
    pub(super) fn new() -> Self {
        Self::default()
    }

    fn reset_counters(&mut self) {
        self.steps_today = 0;
        self.window_jumps_today = 0;
        self.distance_px_today = 0;
        self.step_remainder_px = 0.0;
        self.dist_remainder_px = 0.0;
    }

    pub(super) fn snapshot(&self) -> PedometerSnapshot {
        PedometerSnapshot {
            steps_today: self.steps_today,
            window_jumps_today: self.window_jumps_today,
            distance_px_today: self.distance_px_today,
        }
    }

    pub(super) fn sync_day(&mut self, day: LocalDay) {
        match self.day {
            None => self.day = Some(day),
            Some(prev) if day.0 > prev.0 => {
                self.reset_counters();
                self.day = Some(day);
            }
            // 时间倒退或同日：安全保持单调不崩溃、不回退。
            Some(_) => {}
        }
    }

    pub(super) fn record_horizontal_move(&mut self, prev_x: i32, next_x: i32, scale: f32) {
        let dx_phys = (i64::from(next_x) - i64::from(prev_x)).abs();
        if dx_phys == 0 {
            return;
        }
        let scale = f64::from(safe_scale(scale));
        let dx_logical = dx_phys as f64 / scale;
        if !dx_logical.is_finite() || dx_logical <= 0.0 || dx_logical > PEDOMETER_MAX_STEP_DX_PX {
            return;
        }

        self.dist_remainder_px += dx_logical;
        let whole_px = self.dist_remainder_px.floor();
        if whole_px >= 1.0 {
            self.dist_remainder_px -= whole_px;
            self.distance_px_today = self.distance_px_today.saturating_add(whole_px as u32);
        }

        self.step_remainder_px += dx_logical;
        let steps = (self.step_remainder_px / PEDOMETER_PX_PER_STEP).floor();
        if steps >= 1.0 {
            self.step_remainder_px -= steps * PEDOMETER_PX_PER_STEP;
            self.steps_today = self.steps_today.saturating_add(steps as u32);
        }
    }

    pub(super) fn record_window_jump(&mut self) {
        self.window_jumps_today = self.window_jumps_today.saturating_add(1);
    }
}

impl World {
    /// 导出只读每日猫步计步器与窗顶跳跃里程碑快照。
    pub fn pedometer_snapshot(&self) -> PedometerSnapshot {
        self.pedometer.snapshot()
    }

    /// 同步本地自然日：跨日自动翻篇清零，时间倒退安全保持单调。
    pub(super) fn sync_pedometer_day(&mut self, day: LocalDay) {
        self.pedometer.sync_day(day);
    }

    /// 记录一次自主漫步/追逐移动的水平位移（拖拽拎起、开箱、离场、下落与瞬移均不计步）。
    pub(super) fn record_pedometer_move(&mut self, prev: Point, next: Point) {
        if self.behavior.is_held()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.current == Behavior::Drop
        {
            return;
        }
        self.pedometer
            .record_horizontal_move(prev.x, next.x, self.scale);
    }

    /// 记录一次成功跳上窗顶的里程碑。
    pub(super) fn record_pedometer_window_jump(&mut self) {
        self.pedometer.record_window_jump();
    }
}
