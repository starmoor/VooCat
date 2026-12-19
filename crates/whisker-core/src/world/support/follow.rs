//! 支撑窗瞬移护栏、局部遮挡裁空判定与随窗跟随平移逻辑。

use crate::terrain::{
    LostReason, MIN_STEP_HEIGHT, MIN_WALK_SPAN, Platform, SurfaceId, TELEPORT_GUARD_PX, foot_off_y,
    foot_to_win, half_win_w, scale_px, unoccluded_safe_x, win_to_foot, work_floor_foot_y,
};

use super::super::*;

impl World {
    /// 慢/快通道共用的支撑窗校验：检查左上角瞬移、钳位后脚底位移、局部遮挡裁空与跟随平移。
    pub(super) fn apply_support_rect(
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
}
