//! 拖拽起止增量与显示器布局变更事件处理。

use super::super::*;

impl World {
    pub(super) fn handle_drag_start(&mut self) -> Vec<Effect> {
        if self.depart.is_some() {
            return vec![];
        }
        if self.onboard.is_some() {
            let area = self.area();
            let size = self.size;
            let step = self
                .onboard
                .as_mut()
                .map(|ob| ob.on_cat_click(area, size))
                .unwrap_or_default();
            let now = self.last_mono.unwrap_or(self.last_tick);
            return self.apply_onboard_step(step, now);
        }
        self.exit_laser_safely(true);
        self.exit_peek_box_safely();
        self.exit_treat_safely();
        self.exit_yarn_safely();
        self.exit_breathing_safely();
        self.behavior.start_drag(self.last_mono);
        self.stage_prop.interrupt();
        self.affect
            .apply_impulse(crate::affect::AffectChannel::Fear, 0.12);
        self.clear_support();
        self.landing_fx_ms = None;
        // 状态与发出去的效果一起改，之后的光标事件与节拍才不会重复发同一条效果。
        self.click_through = false;
        vec![
            Effect::CaptureMouse { on: true },
            Effect::SetClickThrough { on: false },
        ]
    }

    pub(super) fn handle_drag_delta(&mut self, dx: i32, dy: i32) -> Vec<Effect> {
        if !self.behavior.is_held() {
            return vec![];
        }
        // 先饱和再加，越界的增量交给 clamped 夹，不在加法上溢出。
        self.pos = self.clamped(Point::new(
            self.pos.x.saturating_add(dx),
            self.pos.y.saturating_add(dy),
        ));
        self.sync_terrain_only(false, self.last_mono.unwrap_or_default());
        vec![Effect::MoveWindow { pos: self.pos }]
    }

    pub(super) fn handle_drag_end(&mut self) -> Vec<Effect> {
        // 没在拖动就什么都不发，与 DragDelta 一致。运行时逢左键松开必发 DragEnd，
        // 不保证之前有 DragStart。
        if !self.behavior.is_held() {
            return vec![];
        }
        // 不同步穿透：此刻手里的光标信息可能是拖动途中的旧值，
        // 下一次轮询带着新位置来时会重新同步，最多晚一个轮询间隔。
        self.sync_terrain_only(false, self.last_mono.unwrap_or_default());
        let rect = self.rect();
        let scale = safe_scale(self.scale);
        let mut effects = vec![Effect::CaptureMouse { on: false }];
        if self.do_not_disturb {
            self.dnd_anchor_pending = true;
        }
        if let Some((snap_pos, landed)) =
            self.behavior
                .end_drag(self.last_mono, self.win_vel[1], rect, &self.terrain, scale)
        {
            self.finish_immediate_drop(snap_pos, landed, self.last_mono, &mut effects);
        }
        effects
    }

    pub(super) fn handle_layout(
        &mut self,
        size: Point,
        work: Rect,
        areas: Vec<Rect>,
        head_offset: Point,
        scale: f32,
    ) -> Vec<Effect> {
        let was_on_window_top = self.support.is_some_and(|s| !s.is_work_floor());
        let was_in_flight = self.behavior.is_jump_in_flight();
        let had_support = self.support.is_some();
        self.scale = safe_scale(scale);
        self.size = Point::new(size.x.max(1), size.y.max(1));
        self.work = work;
        self.areas = if areas.is_empty() { vec![work] } else { areas };
        self.head_offset = head_offset;
        self.pos = self.clamped(self.pos);
        self.reset_motion();
        self.move_nest_with_the_window();
        let area = self.area();
        let size = self.size;
        if let Some(ob) = &mut self.onboard {
            ob.on_layout(area, size);
        }
        let mut effects = self.handle_layout_terrain(was_on_window_top, was_in_flight, had_support);
        if !effects
            .iter()
            .any(|e| matches!(e, Effect::MoveWindow { .. }))
        {
            effects.insert(0, Effect::MoveWindow { pos: self.pos });
        }
        effects
    }
}
