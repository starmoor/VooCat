//! `World` 的窗顶支撑跟踪、失撑宽限隔离与恢复校准。
//! 子模块导航：随窗跟随与遮挡判定 `follow`、随窗稳身惯性、失撑宽限与恢复校准 `loss_and_sway`。

mod follow;
mod loss_and_sway;

use crate::{
    perceive::WindowInfo,
    terrain::{
        LostReason, SurfaceId, TELEPORT_GUARD_PX, TrackedWindow, rect_covers_area, scale_px,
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
}
