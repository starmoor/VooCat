//! `World` 的开箱步骤应用、声音门控、退出编排、朝向/注视/穿透同步与工作区夹紧辅助函数。
//! 子模块导航：屏幕区域选择与气泡裁剪 `geometry`，开箱步骤、声音门控与退出编排 `onboard_and_quit`，动作单调步进、落地与照顾变体门控 `step`。

mod geometry;
mod onboard_and_quit;
mod step;

use super::*;
pub use geometry::fit_speech;
pub(super) use geometry::{pick_area, pick_area_idx};

impl World {
    /// 同步内核最近已知的单调时钟（仅向前推进，不触发任何 `dt` 积分），供 `Event::Windows` 或热重载前对齐时间戳。
    pub fn note_mono(&mut self, now: MonoMs) {
        self.bump_mono(now);
    }

    /// 单调推进已见到的最大单调时刻（倒退时忽略，不回写）。
    pub(super) fn bump_mono(&mut self, now: MonoMs) {
        if self.last_mono.is_none_or(|prev| now > prev) {
            self.last_mono = Some(now);
        }
    }

    /// 以当前世界快照构造只读 `BehaviorContext` 并可变借用 `self.behavior` 执行回调，避免重复拼装。
    pub(super) fn with_behavior<R>(
        &mut self,
        f: impl FnOnce(&mut BehaviorState, &BehaviorContext<'_>) -> R,
    ) -> R {
        let now = self.last_mono.unwrap_or_default();
        let rect = Rect::new(self.pos.x, self.pos.y, self.size.x, self.size.y);
        let area = self.area();
        let quiet_focus = self.pomodoro.is_quiet_focus();
        let dnd_span = if quiet_focus {
            None
        } else {
            self.dnd_blank_span()
        };
        let jump_envelope = self.effective_jump_envelope();
        let max_jump_hops = self.effective_max_jump_hops();
        let action_weights = self.effective_action_weights(now);
        let use_fixed_action_weights = self.debug.use_fixed_action_weights;
        let window_pass_mode = self.debug.window_pass_mode;
        let allow_pass_without_exit = self.debug.allow_pass_without_exit;
        let ctx = BehaviorContext {
            perception: &self.perception,
            needs: self.stats.needs(),
            personality: self.personality,
            age_months: self.age_months,
            window: rect,
            work: area,
            scale: self.scale,
            peers: &self.peers,
            terrain: &self.terrain,
            support: self.support,
            window_terrain: self.window_terrain,
            do_not_disturb: self.do_not_disturb || quiet_focus,
            dnd_span,
            jump_envelope,
            max_jump_hops,
            action_weights,
            use_fixed_action_weights,
            window_pass_mode,
            allow_pass_without_exit,
            affect: self.affect,
        };
        self.behavior.set_held_weight_mod(self.held_weight_mod());
        f(&mut self.behavior, &ctx)
    }

    /// 朝向只有一个事实源：发呆与盯着鼠标时是动画层跟着光标转出来的方向，行为层拿它算头的位置；
    /// 其余行为是行为层自己的方向，动画层跟着对齐，猫才不会睡着或敲着键盘翻身。
    pub(super) fn sync_facing(&mut self) {
        if self.behavior.has_heading() {
            self.anim.face(self.behavior.facing_left);
        } else {
            self.behavior.facing_left = self.anim.facing_left();
        }
    }

    /// 若非拖拽打断探头后猫脚仍位于背景墙前原遮挡窗内部，退回窗外安全 `retreat_x` 并返回移动效果。
    pub(super) fn restore_peek_pos_if_enclosed(
        &mut self,
        win_id: crate::terrain::SurfaceId,
        retreat_x: i32,
    ) -> Option<Effect> {
        let crate::terrain::SurfaceId::WindowTop { id, pid } = win_id else {
            return None;
        };
        let win_rect = crate::terrain::find_floating_window(
            &self.perception.windows,
            id,
            pid,
            self.area(),
            self.scale,
        )?
        .rect;
        let rect = self.rect();
        let cur_fx = self.pos.x.saturating_add(crate::terrain::half_win_w(&rect));
        let (pl, pr) = crate::terrain::padded_blocker_x(win_rect, self.scale);
        if cur_fx > pl && cur_fx < pr {
            let pos = self.clamped(Point::new(retreat_x, self.pos.y));
            if pos != self.pos {
                self.pos = pos;
                return Some(Effect::MoveWindow { pos });
            }
        }
        None
    }

    /// 消费挂起的探头退回坐标并按需追加 `MoveWindow`。
    pub(super) fn flush_peek_restore(&mut self, effects: &mut Vec<Effect>) {
        if let Some((win_id, rx)) = self.behavior.take_peek_restore()
            && let Some(mv) = self.restore_peek_pos_if_enclosed(win_id, rx)
        {
            effects.push(mv);
        }
    }

    /// 睡着/拖拽/下落/跳跃时密码框聚焦不中断；若密码框一直没失焦而猫回到普通态，立刻补上捂眼。
    pub(super) fn sync_password_cover(&mut self, now: MonoMs) {
        if self.perception.password_focus
            && !self.behavior.suppresses_password_cover()
            && !self.cover.is_covering()
            && self.cover.set_password_focus(true, false, now)
        {
            self.behavior.stop_for_privacy(now);
        }
    }

    pub(super) fn sync_external_gaze(&mut self) {
        if self.gaze.external() != self.explicit_look {
            self.gaze.set_external(self.explicit_look);
        }
    }

    /// 点击穿透只在“已知光标压在透明处且没在拖动”时打开。光标位置未知时保持可点，
    /// 免得启动瞬间猫点不动。状态没变就不发效果。
    pub(super) fn sync_click_through(&mut self) -> Vec<Effect> {
        let want = self.cursor.is_some() && !self.behavior.is_held() && !self.on_body;
        if want == self.click_through {
            vec![]
        } else {
            self.click_through = want;
            vec![Effect::SetClickThrough { on: want }]
        }
    }

    pub(super) fn cursor_near(&self) -> bool {
        self.cursor
            .is_some_and(|c| self.rect().inflated(NEAR_MARGIN).contains(c))
    }

    /// 窗口整个留在它所在的那块屏里。屏比窗口还小时贴左上角。
    /// 按并集夹的话，从高屏拖到矮屏时窗口可以停在矮屏下沿外面，整只猫不见了。
    pub(super) fn clamped(&self, pos: Point) -> Point {
        let rect = Rect::new(pos.x, pos.y, self.size.x, self.size.y);
        let area = pick_area(&self.areas, rect).unwrap_or(self.work);
        clamp_point(pos, &area, &rect)
    }

    /// 窗口换了屏就把窝搬过去。窝留在别的屏上，回窝只是走到这块屏的边上，睡在屏缝里。
    pub(super) fn move_nest_with_the_window(&mut self) {
        let area = self.area();
        if area == self.home_area {
            return;
        }
        self.home_area = area;
        if !area.contains(self.behavior.nest) {
            self.behavior.nest = home_nest(&area, &self.rect());
        }
    }
}
