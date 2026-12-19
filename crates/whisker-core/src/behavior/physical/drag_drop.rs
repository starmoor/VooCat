//! 拎起 `Held` 与下落 `Drop` 物理入口：处理左键拎起、松手初速夹限、失撑跌落与平台吸附。

use crate::terrain::{TerrainMap, foot_to_win, win_to_foot};

use super::super::*;

const MAX_RELEASE_VY: f32 = 650.0;

impl BehaviorState {
    /// 左键拎起：清空当前计划与待办并立刻进入 `Held`（`started` 取最近已知 `MonoMs`）。
    pub fn start_drag(&mut self, now: Option<MonoMs>) {
        if self.current == Behavior::Held {
            return;
        }
        self.peek_roll = None;
        self.peek_restore = None;
        self.window_pass = None;
        self.runner.clear_queue();
        self.runner.active = ActiveAction {
            behavior: Behavior::Held,
            started: now,
            deadline: None,
            phase: 0.0,
            on_fail: StepFail::Abort,
            payload: ActionPayload::Held { struggled: false },
        };
        #[cfg(test)]
        let prev = self.current;
        self.current = Behavior::Held;
        #[cfg(test)]
        self.stats.record_behavior(prev, Behavior::Held);
        self.micros.sync_host(Behavior::Held);
        self.dizzy.reset_orbit();
        self.dizzy.reset_shake();
        self.pending_flavor = None;
        self.interest = 0.0;
        self.near_cursor_ms = 0;
        self.wander_idle_ms = 0;
    }

    /// 左键松手：从 `Held` 进入 `Drop`。若已在某可见平台 `[-4*s, +2*s]` 容差内（或低于地面线）则立刻吸附并开始 180ms 压扁缓冲。
    pub fn end_drag(
        &mut self,
        now: Option<MonoMs>,
        win_vel_y_logical: f32,
        window: Rect,
        terrain: &TerrainMap,
        scale: f32,
    ) -> Option<(Point, LandingEvent)> {
        let ActionPayload::Held { struggled } = self.runner.active.payload else {
            return None;
        };
        let s = safe_scale(scale);
        let raw_vy = if win_vel_y_logical.is_finite() {
            win_vel_y_logical * s
        } else {
            0.0
        };
        let vy = raw_vy.clamp(0.0, MAX_RELEASE_VY * s);
        self.enter_drop(now, vy, struggled, window, terrain, s)
    }

    /// 因失撑、关闭窗顶地形、跨屏悬空或读档悬空切入 `Drop(vx=0, vy=0)`，清空计划与待办。
    pub fn start_drop(
        &mut self,
        now: Option<MonoMs>,
        window: Rect,
        terrain: &TerrainMap,
        scale: f32,
    ) -> Option<(Point, LandingEvent)> {
        self.peek_roll = None;
        self.peek_restore = None;
        self.window_pass = None;
        self.runner.clear_queue();
        self.pending_flavor = None;
        self.interest = 0.0;
        self.near_cursor_ms = 0;
        self.enter_drop(now, 0.0, false, window, terrain, safe_scale(scale))
    }

    fn enter_drop(
        &mut self,
        now: Option<MonoMs>,
        vy: f32,
        struggled: bool,
        window: Rect,
        terrain: &TerrainMap,
        s: f32,
    ) -> Option<(Point, LandingEvent)> {
        self.dizzy.reset_orbit();
        self.dizzy.reset_shake();
        let foot = win_to_foot(Point::new(window.x, window.y), &window, s);
        let wf = terrain.work_floor();
        let snapped = (vy >= 0.0)
            .then(|| {
                terrain
                    .snap_on_entry(foot)
                    .or_else(|| (foot.y > wf.y).then_some(wf))
            })
            .flatten();
        if let Some(platform) = snapped {
            let area = terrain.area();
            let land_foot = Point::new(platform.clamp_x(foot.x), platform.y);
            let land_win = clamp_point(foot_to_win(land_foot, &window, s), &area, &window);
            let impact = geom::landing_impact(vy, s);
            let drop_height_logical =
                (i64::from(land_win.y) - i64::from(window.y)).max(0) as f32 / s;
            self.runner.active = ActiveAction {
                behavior: Behavior::Drop,
                started: now,
                deadline: None,
                phase: 0.0,
                on_fail: StepFail::Abort,
                payload: ActionPayload::Drop {
                    vx: 0.0,
                    vy: 0.0,
                    start_y: window.y,
                    from_struggle: struggled,
                    landing_ms: Some(0),
                    impact,
                },
            };
            #[cfg(test)]
            let prev = self.current;
            self.current = Behavior::Drop;
            #[cfg(test)]
            self.stats.record_behavior(prev, Behavior::Drop);
            self.micros.sync_host(Behavior::Drop);
            Some((
                land_win,
                LandingEvent {
                    impact,
                    drop_height_logical,
                    from_struggle: struggled,
                    surface: platform.id,
                },
            ))
        } else {
            self.runner.active = ActiveAction {
                behavior: Behavior::Drop,
                started: now,
                deadline: None,
                phase: 0.0,
                on_fail: StepFail::Abort,
                payload: ActionPayload::Drop {
                    vx: 0.0,
                    vy,
                    start_y: window.y,
                    from_struggle: struggled,
                    landing_ms: None,
                    impact: 0.0,
                },
            };
            #[cfg(test)]
            let prev = self.current;
            self.current = Behavior::Drop;
            #[cfg(test)]
            self.stats.record_behavior(prev, Behavior::Drop);
            self.micros.sync_host(Behavior::Drop);
            None
        }
    }
}
