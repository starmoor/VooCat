//! `World` 的窗顶支撑跟踪、失撑宽限隔离与恢复校准。

use crate::{
    perceive::WindowInfo,
    terrain::{
        COYOTE_LOST_MIN_MISSES, COYOTE_LOST_MS, LostReason, MIN_STEP_HEIGHT, MIN_WALK_SPAN,
        Platform, SurfaceId, TELEPORT_GUARD_PX, TrackedWindow, foot_off_y, foot_to_win, half_win_w,
        rect_covers_area, scale_px, unoccluded_safe_x, win_to_foot, work_floor_foot_y,
    },
};

use super::*;

/// 随窗平移触发稳身微姿的最小逻辑位移（逻辑像素），滤除 1px 级抖动。
const PLATFORM_SWAY_MIN_DX: f32 = 2.0;
/// 产生单位稳身脉冲对应的水平逻辑位移（逻辑像素）。
const PLATFORM_SWAY_REF_DX: f32 = 100.0;
/// 单次随窗位移注入的最大脉冲增量，防止单拍过猛。
const PLATFORM_SWAY_STEP_MAX: f32 = 0.85;
/// 稳身脉冲的指数衰减率（1/秒，半衰期约 107ms，约 0.45s 回归平稳）。
const PLATFORM_SWAY_DECAY_RATE: f32 = 6.5;
/// 稳身脉冲归零阈值，低于此值直接清零并退出 60fps 结算。
pub(super) const PLATFORM_SWAY_EPS: f32 = 0.005;

impl World {
    /// 处理慢通道全量 Z 序窗口快照：重建地形、复核当前窗顶支撑（含遮挡清除与记录）。
    pub(super) fn handle_windows(&mut self, list: Vec<WindowInfo>) -> Vec<Effect> {
        self.perception.snapshot_windows(list);
        let now = self.last_mono.unwrap_or_default();
        let tracked_id = self.support.filter(|s| !s.is_work_floor());
        let prev_rect = self
            .support_rect
            .or_else(|| tracked_id.and_then(|id| self.terrain.window_rect_of(id)));
        let mut effects = self.sync_area_and_terrain(true, now);
        if self.onboard.is_some()
            || self.depart.is_some()
            || !self.window_terrain
            || self.do_not_disturb
        {
            return effects;
        }
        self.refresh_window_occlusion(now);
        let Some(id) = tracked_id else {
            return effects;
        };
        if self.support != Some(id) || !self.behavior.requires_support() {
            return effects;
        }
        match self.terrain.window_rect_of(id) {
            None => self.record_support_lost(now, LostReason::MissingOrMoved, false),
            Some(new_rect) => {
                let prev = prev_rect.unwrap_or(new_rect);
                let has_above = self.terrain.has_above_occluders(id);
                if let Some(mv) = self.apply_support_rect(id, prev, new_rect, has_above, true, now)
                {
                    effects.push(mv);
                }
            }
        }
        effects.extend(self.check_support_lost_drop(now));
        effects
    }

    /// 处理 100ms 快通道单窗查询：飞行目标原位更新，或当前支撑窗随窗平移与失撑宽限推进。
    pub(super) fn handle_window_tracked(
        &mut self,
        id: u64,
        state: Option<TrackedWindow>,
        now: MonoMs,
    ) -> Vec<Effect> {
        if self.last_mono.is_some_and(|prev| now < prev) {
            return Vec::new();
        }
        self.bump_mono(now);
        if !self.window_terrain
            || self.do_not_disturb
            || self.onboard.is_some()
            || self.depart.is_some()
        {
            return Vec::new();
        }
        // 1. 跳跃飞行中盯目标窗：原位更新供下一拍 `tick_jump` 决定继续、贴合或中断转 Drop。
        if self.behavior.is_jump_in_flight()
            && let Some(surf @ SurfaceId::WindowTop { id: tid, pid }) = self.behavior.jump_target()
            && tid == id
        {
            match state {
                Some(tw) if tw.pid == pid && tw.visible && !tw.minimized && !tw.cloaked => {
                    let moved = self.terrain.window_rect_of(surf) != Some(tw.rect);
                    let (segs, has_above) = self.terrain.clip_tracked_window(surf, tw.rect);
                    self.terrain.apply_tracked_update(surf, tw.rect, &segs, now);
                    if (moved && has_above) || rect_covers_area(tw.rect, self.area(), self.scale) {
                        self.terrain_recheck = true;
                    }
                }
                _ => {
                    self.terrain
                        .apply_tracked_update(surf, Rect::default(), &[], now);
                    self.terrain_recheck = true;
                }
            }
            return Vec::new();
        }
        // 1b. 探头或窗后穿行期间盯全部遮挡窗口，同步矩形并失效路由缓存。
        if let Some(pid) = self.behavior.occluded_window_pid(id) {
            let mut changed = false;
            match state {
                Some(tw) if tw.pid == pid && tw.visible && !tw.minimized && !tw.cloaked => {
                    match self
                        .perception
                        .windows
                        .iter_mut()
                        .find(|w| w.id == id && w.pid == pid)
                    {
                        Some(w) if w.rect != tw.rect => {
                            w.rect = tw.rect;
                            self.terrain.bump_revision();
                            self.terrain_recheck = true;
                            changed = true;
                        }
                        Some(_) => {}
                        None => {
                            self.terrain_recheck = true;
                            changed = true;
                        }
                    }
                }
                _ => {
                    self.perception
                        .windows
                        .retain(|w| !(w.id == id && w.pid == pid));
                    self.terrain.bump_revision();
                    self.terrain_recheck = true;
                    changed = true;
                }
            }
            if changed {
                self.refresh_window_occlusion(now);
            }
            return Vec::new();
        }
        // 2. 站立/走动/蓄力/落地缓冲期间盯当前支撑窗。
        let Some(surf @ SurfaceId::WindowTop { id: sid, pid }) = self.support else {
            return Vec::new();
        };
        if sid != id || !self.behavior.requires_support() {
            return Vec::new();
        }
        let mut effects = Vec::new();
        let Some(tw) =
            state.filter(|tw| tw.pid == pid && tw.visible && !tw.minimized && !tw.cloaked)
        else {
            self.record_support_lost(now, LostReason::MissingOrMoved, true);
            effects.extend(self.check_support_lost_drop(now));
            return effects;
        };
        let s = safe_scale(self.scale);
        let prev_rect = self
            .support_rect
            .or_else(|| self.terrain.window_rect_of(surf))
            .unwrap_or(tw.rect);
        let dx = i64::from(tw.rect.x) - i64::from(prev_rect.x);
        let dy = i64::from(tw.rect.y) - i64::from(prev_rect.y);
        let guard = i64::from(scale_px(TELEPORT_GUARD_PX, s));
        if dx.abs() > guard || dy.abs() > guard {
            if rect_covers_area(tw.rect, self.area(), s) {
                self.terrain_recheck = true;
            }
            self.support_rect = Some(prev_rect);
            self.record_support_lost(now, LostReason::MissingOrMoved, false);
            effects.extend(self.check_support_lost_drop(now));
            return effects;
        }
        let (segs, has_above) = self.terrain.clip_tracked_window(surf, tw.rect);
        self.terrain.apply_tracked_update(surf, tw.rect, &segs, now);
        if ((dx != 0 || dy != 0 || tw.rect.w != prev_rect.w || tw.rect.h != prev_rect.h)
            && has_above)
            || rect_covers_area(tw.rect, self.area(), s)
        {
            self.terrain_recheck = true;
        }
        if let Some(mv) = self.apply_support_rect(surf, prev_rect, tw.rect, has_above, false, now) {
            effects.push(mv);
        }
        effects.extend(self.check_support_lost_drop(now));
        effects
    }

    /// 按最新窗口快照原地刷新探头与窗后穿行遮挡态，避免全屏/最大化切换后残留半身阴影。
    pub(super) fn refresh_window_occlusion(&mut self, now: MonoMs) {
        let keep_for_privacy = self.cover.is_active();
        self.with_behavior(|behavior, ctx| {
            behavior.refresh_window_occlusion(ctx, keep_for_privacy, now);
        });
    }

    /// 慢/快通道共用的支撑窗校验：检查左上角瞬移、钳位后脚底位移、局部遮挡裁空与跟随平移。
    fn apply_support_rect(
        &mut self,
        id: SurfaceId,
        prev_rect: Rect,
        new_rect: Rect,
        has_above: bool,
        from_slow: bool,
        now: MonoMs,
    ) -> Option<Effect> {
        let s = safe_scale(self.scale);
        let guard = i64::from(scale_px(TELEPORT_GUARD_PX, s));
        let dx = i64::from(new_rect.x) - i64::from(prev_rect.x);
        let dy = i64::from(new_rect.y) - i64::from(prev_rect.y);
        if dx.abs() > guard || dy.abs() > guard {
            // 保留旧锚点，防止慢通道重建后紧接的快通道把猫瞬移拖走。
            self.support_rect = Some(prev_rect);
            self.record_support_lost(now, LostReason::MissingOrMoved, false);
            return None;
        }
        let rect = self.rect();
        let area = self.area();
        let cur_foot = win_to_foot(self.pos, &rect, s);
        let desired_fx =
            (i64::from(cur_foot.x) + dx).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        if let Some(p) = self.terrain.find_platform(id, desired_fx) {
            let clamped_fx = p.clamp_x(desired_fx);
            if (i64::from(clamped_fx) - i64::from(cur_foot.x)).abs() > guard {
                // 左侧被遮挡或右侧骤缩导致钳位后位移超瞬移护栏，不拖走猫。
                self.support_rect = Some(prev_rect);
                self.record_support_lost(now, LostReason::MissingOrMoved, false);
                return None;
            }
            let (unocc_l, unocc_r) = unoccluded_safe_x(new_rect, area, rect, s);
            if has_above
                && desired_fx >= unocc_l
                && desired_fx <= unocc_r
                && !p.contains_x(desired_fx)
            {
                // 窗口未缩窄且未触屏边，但脚下局部被上方窗口裁空：按遮挡失撑而非横移躲开。
                self.support_rect = Some(prev_rect);
                if !from_slow {
                    self.terrain_recheck = true;
                }
                self.record_support_lost(now, LostReason::Occluded, false);
                return None;
            }
            // 慢通道证实窗口可见：允许清除任意原因（含 Occluded）；快通道仅能清除 MissingOrMoved。
            if from_slow
                || self
                    .support_lost
                    .is_some_and(|l| l.reason == LostReason::MissingOrMoved)
            {
                self.support_lost = None;
            }
            self.support_rect = Some(new_rect);
            self.follow_platform(p, dx, desired_fx)
        } else {
            let reason = self.classify_empty_window(new_rect, has_above);
            if !from_slow && reason == LostReason::Occluded {
                self.terrain_recheck = true;
            }
            self.record_support_lost(now, reason, false);
            None
        }
    }

    fn classify_empty_window(&self, rect: Rect, has_above: bool) -> LostReason {
        if !has_above || rect.w <= 0 || rect.h <= 0 {
            return LostReason::MissingOrMoved;
        }
        let s = safe_scale(self.scale);
        let area = self.area();
        let win = self.rect();
        let min_y = area.y.saturating_add(foot_off_y(s));
        let max_y = work_floor_foot_y(&area, &win, s).saturating_sub(scale_px(MIN_STEP_HEIGHT, s));
        let (safe_l, safe_r) = unoccluded_safe_x(rect, area, win, s);
        if rect.y < min_y
            || rect.y > max_y
            || safe_r.saturating_sub(safe_l) < scale_px(MIN_WALK_SPAN, s)
        {
            LostReason::MissingOrMoved
        } else {
            LostReason::Occluded
        }
    }

    fn follow_platform(&mut self, p: Platform, dx: i64, desired_fx: i32) -> Option<Effect> {
        let s = safe_scale(self.scale);
        let rect = self.rect();
        let area = self.area();
        let new_fx = p.clamp_x(desired_fx);
        let new_win = clamp_point(foot_to_win(Point::new(new_fx, p.y), &rect, s), &area, &rect);
        let hw = half_win_w(&rect);
        let min_wx = p.safe_l.saturating_sub(hw);
        let max_wx = p.safe_r.saturating_sub(hw).max(min_wx);
        let dx_i32 = dx.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        self.behavior
            .shift_walk_target(dx_i32, min_wx, max_wx, new_win.y);
        if new_win != self.pos {
            let actual_dx = i64::from(new_win.x) - i64::from(self.pos.x);
            self.pos = new_win;
            self.impulse_platform_sway(actual_dx, s);
            Some(Effect::MoveWindow { pos: new_win })
        } else {
            None
        }
    }

    /// 当前是否允许触发或叠加随窗平移稳身微姿（仅站立于窗顶且未睡眠/捂眼/悬空/开箱/退场）。
    pub(super) fn can_apply_platform_sway(&self) -> bool {
        self.support.is_some_and(|s| !s.is_work_floor())
            && self.onboard.is_none()
            && self.depart.is_none()
            && !self.cover.is_active()
            && !self.behavior.is_physical()
            && self.behavior.current != Behavior::Sleep
    }

    /// 随窗水平平移时按 DPI `scale` 归一化注入克制的稳身惯性脉冲（不触发 `Held`）。
    fn impulse_platform_sway(&mut self, actual_dx: i64, scale: f32) {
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
    pub(super) fn decay_platform_sway(&mut self, dt_ms: f32) {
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

    pub(super) fn record_support_lost(&mut self, now: MonoMs, reason: LostReason, vanished: bool) {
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
    pub(super) fn check_support_lost_drop(&mut self, now: MonoMs) -> Vec<Effect> {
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

    pub(super) fn enter_support_lost_drop(&mut self, now: Option<MonoMs>) -> Vec<Effect> {
        let lost = self.support.take().filter(|s| !s.is_work_floor());
        let prev_support_rect = self.support_rect.take();
        let lost_state = self.support_lost.take();
        self.platform_sway = 0.0;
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
    pub(super) fn calibrate_support_after_restore(&mut self) {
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
