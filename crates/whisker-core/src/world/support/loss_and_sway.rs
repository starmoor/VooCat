//! `World` 的随窗平移稳身惯性、失撑宽限状态机与恢复后支撑校准。

use crate::terrain::{
    COYOTE_LOST_MIN_MISSES, COYOTE_LOST_MS, LostReason, foot_to_win, win_to_foot,
};

use super::super::*;
use super::{
    PLATFORM_SWAY_DECAY_RATE, PLATFORM_SWAY_EPS, PLATFORM_SWAY_MIN_DX, PLATFORM_SWAY_REF_DX,
    PLATFORM_SWAY_STEP_MAX,
};

impl World {
    /// 当前是否允许触发或叠加随窗平移稳身微姿（仅站立于窗顶且未睡眠/捂眼/悬空/开箱/退场）。
    pub(in crate::world) fn can_apply_platform_sway(&self) -> bool {
        self.support.is_some_and(|s| !s.is_work_floor())
            && self.onboard.is_none()
            && self.depart.is_none()
            && !self.cover.is_active()
            && !self.behavior.is_physical()
            && self.behavior.current != Behavior::Sleep
    }

    /// 随窗水平平移时按 DPI `scale` 归一化注入克制的稳身惯性脉冲（不触发 `Held`）。
    pub(super) fn impulse_platform_sway(&mut self, actual_dx: i64, scale: f32) {
        if !self.can_apply_platform_sway() || actual_dx == 0 {
            return;
        }
        let logical_dx = actual_dx as f32 / safe_scale(scale);
        if !logical_dx.is_finite() || logical_dx.abs() < PLATFORM_SWAY_MIN_DX {
            return;
        }
        let delta = (logical_dx / PLATFORM_SWAY_REF_DX)
            .clamp(-PLATFORM_SWAY_STEP_MAX, PLATFORM_SWAY_STEP_MAX);
        let prev = if self.platform_sway.is_finite() {
            self.platform_sway
        } else {
            0.0
        };
        self.platform_sway = (prev + delta).clamp(-1.0, 1.0);
    }

    /// 每拍按 `dt_ms` 指数衰减随窗稳身脉冲；离开允许态或大幅跳帧时立刻清零。
    pub(in crate::world) fn decay_platform_sway(&mut self, dt_ms: f32) {
        if !self.can_apply_platform_sway()
            || !self.platform_sway.is_finite()
            || dt_ms >= POSE_SNAP_GAP_MS as f32
        {
            self.platform_sway = 0.0;
            return;
        }
        if dt_ms > 0.0 && self.platform_sway.abs() >= PLATFORM_SWAY_EPS {
            let dt_s = (dt_ms / 1000.0).max(0.0);
            self.platform_sway *= (-PLATFORM_SWAY_DECAY_RATE * dt_s).exp();
        }
        if self.platform_sway.abs() < PLATFORM_SWAY_EPS {
            self.platform_sway = 0.0;
        }
    }

    pub(in crate::world) fn record_support_lost(
        &mut self,
        now: MonoMs,
        reason: LostReason,
        vanished: bool,
    ) {
        self.support_lost = match self.support_lost {
            Some(prev) => {
                // `Occluded` 优先级高于 `MissingOrMoved`，避免快通道把遮挡原因降级后误清除。
                let merged = if prev.reason == LostReason::Occluded {
                    LostReason::Occluded
                } else {
                    reason
                };
                // 同一 `mono` 上快慢通道叠加只计一次观测，防止单拍抖动直接打满 `COYOTE_LOST_MIN_MISSES`。
                let newer = now > prev.last_mono;
                Some(SupportLost {
                    since: prev.since,
                    last_mono: if newer { now } else { prev.last_mono },
                    count: if newer {
                        prev.count.saturating_add(1)
                    } else {
                        prev.count
                    },
                    reason: merged,
                    vanished: if newer {
                        vanished
                    } else {
                        prev.vanished || vanished
                    },
                })
            }
            None => Some(SupportLost {
                since: now,
                last_mono: now,
                count: 1,
                reason,
                vanished,
            }),
        };
    }

    /// 检查双门控失撑宽限（连续 `>= 2` 次且持续 `>= 240ms`）；触发时清空计划并切入 `Drop(vy=0)`。
    pub(in crate::world) fn check_support_lost_drop(&mut self, now: MonoMs) -> Vec<Effect> {
        if self.onboard.is_some() || !self.behavior.requires_support() {
            self.support_lost = None;
            return Vec::new();
        }
        if let Some(lost) = self.support_lost
            && lost.count >= COYOTE_LOST_MIN_MISSES
            && now >= lost.since
            && now.0.saturating_sub(lost.since.0) >= COYOTE_LOST_MS
        {
            return self.enter_support_lost_drop(Some(now));
        }
        Vec::new()
    }

    pub(in crate::world) fn enter_support_lost_drop(&mut self, now: Option<MonoMs>) -> Vec<Effect> {
        let lost = self.support.take().filter(|s| !s.is_work_floor());
        let prev_support_rect = self.support_rect.take();
        let lost_state = self.support_lost.take();
        self.platform_sway = 0.0;
        self.cancel_stationary_activities();
        // 仅当 `terrain` 仍停留在旧锚点矩形时才撤掉旧段；若慢通道已将窗重建到瞬移后的新位置，保留新位置防隧穿。
        if let Some(id) = lost {
            let cur_rect = self.terrain.window_rect_of(id);
            if cur_rect.is_some() && prev_support_rect.is_none_or(|prev| cur_rect == Some(prev)) {
                if lost_state.is_some_and(|l| l.vanished) {
                    let ts = now.or(self.last_mono).unwrap_or_default();
                    self.terrain
                        .apply_tracked_update(id, Rect::default(), &[], ts);
                } else {
                    self.terrain.clear_window_segments(id);
                }
            }
            if self.window_terrain {
                self.terrain_recheck = true;
            }
        }
        let rect = self.rect();
        let scale = safe_scale(self.scale);
        let mut effects = Vec::new();
        if let Some((snap_pos, landed)) = self.behavior.start_drop(now, rect, &self.terrain, scale)
        {
            self.finish_immediate_drop(snap_pos, landed, now, &mut effects);
        }
        effects
    }

    /// `World::restore` 或开箱结束后的支撑校准：若位置高于 `WorkFloor` 且不在任何平台吸附带内，切入 `Drop` 避免滞空。
    pub(in crate::world) fn calibrate_support_after_restore(&mut self) {
        self.reset_terrain_state(false);
        let now = self.last_mono.unwrap_or_default();
        self.sync_terrain_only(true, now);
        let rect = self.rect();
        let s = safe_scale(self.scale);
        let foot = win_to_foot(self.pos, &rect, s);
        let wf = self.terrain.work_floor();
        if foot.y >= wf.y {
            self.support = Some(wf.id);
        } else if let Some(p) = self.terrain.snap_on_entry(foot) {
            self.support = Some(p.id);
            self.support_rect = self.terrain.window_rect_of(p.id);
            let snapped = self.clamped(foot_to_win(Point::new(p.clamp_x(foot.x), p.y), &rect, s));
            self.pos = snapped;
            self.prev_pos = snapped;
        } else if self.onboard.is_none() {
            // 上方已排除 `foot.y >= wf.y` 与 `snap_on_entry`，此处必定进入悬空 `Drop`。
            let _ = self
                .behavior
                .start_drop(self.last_mono, rect, &self.terrain, s);
        }
    }
}
