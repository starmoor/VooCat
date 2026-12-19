//! 窗后穿行与停驻遮挡的实时复核：窗口快照变化、模式切换及行进中动态并入/退出的状态维护。

use super::*;

impl BehaviorState {
    /// 复核非行走态的窗后停驻遮挡：窗口被移开、抬高、关闭或关闭开关时立即释放（揪出小猫）。
    pub(crate) fn refresh_sheltered_window_pass(&mut self, ctx: &Context, keep_for_privacy: bool) {
        let Some(mut pass) = self.window_pass.take() else {
            return;
        };
        if !pass.inside
            || !allows_sheltered_pass(self.current)
            || !ctx.window_terrain
            || ctx.do_not_disturb
            || (!ctx.allow_pass_without_exit && !keep_for_privacy)
            || ctx.support.is_some_and(|id| !id.is_work_floor())
        {
            return;
        }
        let Some(style) = ctx.window_pass_mode.behind_style() else {
            return;
        };
        let cur_fx = ctx.window.x.saturating_add(half_win_w(&ctx.window));
        let (live_windows, _, _, primary, _) =
            collect_live_pass_windows(&pass.windows, cur_fx, ctx);
        let Some(primary) = primary else {
            return;
        };
        pass.primary = primary;
        pass.windows = live_windows;
        pass.style = style;
        pass.inside = true;
        self.window_pass = Some(pass);
    }

    /// 窗口快照或快通道跟踪更新时实时复核遮挡态：探头目标或穿行遮挡窗失效/落入背景墙后原地清掉阴影。
    pub(crate) fn refresh_window_occlusion(
        &mut self,
        ctx: &Context,
        keep_for_privacy: bool,
        now: MonoMs,
    ) {
        if let Some(id) = self.peek_window()
            && super::super::super::peek::find_live_window(ctx, id).is_none()
        {
            self.cancel_peek_in_place(now);
        }
        if self.window_pass.is_none() {
            return;
        }
        if self.current == Behavior::Walk {
            self.prune_active_window_pass(ctx);
        } else {
            self.refresh_sheltered_window_pass(ctx, keep_for_privacy);
        }
    }

    fn prune_active_window_pass(&mut self, ctx: &Context) {
        let Some(mut pass) = self.window_pass.take() else {
            return;
        };
        if !ctx.window_terrain
            || ctx.do_not_disturb
            || ctx.support.is_some_and(|id| !id.is_work_floor())
        {
            return;
        }
        let Some(style) = ctx.window_pass_mode.behind_style() else {
            return;
        };
        let cur_fx = ctx.window.x.saturating_add(half_win_w(&ctx.window));
        let (live_windows, span_l, span_r, primary, _) =
            collect_live_pass_windows(&pass.windows, cur_fx, ctx);
        if live_windows.is_empty() {
            return;
        }
        let inside = primary.is_some();
        let exited = (pass.from_left && cur_fx >= span_r) || (!pass.from_left && cur_fx <= span_l);
        if !inside && ((cur_fx > span_l && cur_fx < span_r) || exited) {
            return;
        }
        pass.primary = primary.unwrap_or(live_windows[0]);
        pass.windows = live_windows;
        pass.style = style;
        pass.inside = inside;
        self.window_pass = Some(pass);
    }

    /// 复核活跃窗后穿行状态：动态并入新贴靠障碍窗；窗口消失/被拖开留缝、抬高、模式切换、出界或走出对侧时原地清除。
    pub(in super::super::super) fn update_active_window_pass(
        &mut self,
        ctx: &Context,
        target_win_x: i32,
    ) -> ActivePassStatus {
        let Some(mut pass) = self.window_pass.take() else {
            return ActivePassStatus::default();
        };
        if !ctx.window_terrain
            || ctx.do_not_disturb
            || ctx.support.is_some_and(|id| !id.is_work_floor())
        {
            return ActivePassStatus::default();
        }
        let Some(style) = ctx.window_pass_mode.behind_style() else {
            return ActivePassStatus::default();
        };
        let s = safe_scale(ctx.scale);
        let hw = half_win_w(&ctx.window);
        let cur_fx = ctx.window.x.saturating_add(hw);
        let (mut live_windows, span_l, span_r, primary, blockers) =
            collect_live_pass_windows(&pass.windows, cur_fx, ctx);
        if live_windows.is_empty() {
            return ActivePassStatus::default();
        }
        let inside = primary.is_some();
        if !inside && cur_fx > span_l && cur_fx < span_r {
            // 连穿窗口中途被拖开导致猫落入清晰空隙时释放穿行态，交由常规避障决策。
            return ActivePassStatus::default();
        }
        let target_fx = target_win_x.saturating_add(hw);
        if inside && target_fx != cur_fx {
            pass.from_left = target_fx > cur_fx;
        }
        let (span_l, span_r) = grow_blocker_cluster(
            &mut live_windows,
            (span_l, span_r),
            pass.from_left,
            &blockers,
            s,
        );
        let exit_fx = if pass.from_left { span_r } else { span_l };
        let raw_exit = exit_fx.saturating_sub(hw);
        let (min_x, max_x, _) = grounded_bounds(ctx);
        let exit_win_x = if raw_exit >= min_x && raw_exit <= max_x {
            Some(raw_exit)
        } else if ctx.allow_pass_without_exit {
            None
        } else {
            return ActivePassStatus::default();
        };
        let exited = if pass.from_left {
            cur_fx >= span_r
        } else {
            cur_fx <= span_l
        };
        if exited {
            return ActivePassStatus::default();
        }
        let reversed_before_entry = !inside
            && if pass.from_left {
                target_fx < span_l
            } else {
                target_fx > span_r
            };
        if reversed_before_entry {
            return ActivePassStatus::default();
        }
        let from_left = pass.from_left;
        pass.primary = primary.unwrap_or(live_windows[0]);
        pass.windows.clone_from(&live_windows);
        pass.style = style;
        pass.exit_win_x = exit_win_x;
        pass.inside = inside;
        self.window_pass = Some(pass);
        ActivePassStatus {
            ignore: live_windows,
            exit_win_x,
            from_left,
            inside,
        }
    }
}
