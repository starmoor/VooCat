//! 分段注视的目标切换、方向向量求解、随机数辅助与插值工具函数。

use crate::{geom::Point, perceive::Presence, time::MonoMs};

use super::{
    ACTIVE_GAP_MAX_MS, ACTIVE_GAP_MIN_MS, FIXATION_MAX_MS, FIXATION_MIN_MS, GAZE_RANGE_X,
    GAZE_RANGE_Y, Gaze, GazeInput, GazeTarget, IDLE_FIXATION_MAX_MS, IDLE_FIXATION_MIN_MS,
    IDLE_GAP_MAX_MS, IDLE_GAP_MIN_MS,
};

impl Gaze {
    pub(super) fn transition(&mut self, input: &GazeInput) {
        if self.target != GazeTarget::Rest {
            // 刚看完一段，歇一下。
            self.target = GazeTarget::Rest;
            let gap = match input.presence {
                Presence::Active => self.rand_range(ACTIVE_GAP_MIN_MS, ACTIVE_GAP_MAX_MS),
                _ => self.rand_range(IDLE_GAP_MIN_MS, IDLE_GAP_MAX_MS),
            };
            self.until = MonoMs(input.now.0.saturating_add(gap));
            return;
        }

        // 停顿结束，挑下一个注视目标。权重：光标 55%、活动窗口 30%、随便看 15%。
        let has_cursor = input.input_available && input.cursor.is_some();
        let has_window = input.active_window.is_some();
        let roll = self.next_rand() % 100;
        self.target = if roll < 55 {
            if has_cursor {
                GazeTarget::Cursor
            } else if has_window {
                GazeTarget::ActiveWindow
            } else {
                GazeTarget::Ambient
            }
        } else if roll < 85 {
            if has_window {
                GazeTarget::ActiveWindow
            } else if has_cursor {
                GazeTarget::Cursor
            } else {
                GazeTarget::Ambient
            }
        } else {
            GazeTarget::Ambient
        };

        if self.target == GazeTarget::Ambient {
            let rx = (self.next_rand() % 1000) as f32 / 1000.0 * 1.7 - 0.85;
            let ry = (self.next_rand() % 1000) as f32 / 1000.0 * 1.0 - 0.55;
            self.ambient_dir = (rx, ry);
        } else if self.target == GazeTarget::ActiveWindow {
            let bx = (self.next_rand() % 1000) as f32 / 1000.0 * 0.5 - 0.25;
            let by = (self.next_rand() % 1000) as f32 / 1000.0 * 0.5 - 0.25;
            self.window_bias = (bx, by);
        }

        let dur = match input.presence {
            Presence::Active => self.rand_range(FIXATION_MIN_MS, FIXATION_MAX_MS),
            _ => self.rand_range(IDLE_FIXATION_MIN_MS, IDLE_FIXATION_MAX_MS),
        };
        self.until = MonoMs(input.now.0.saturating_add(dur));
    }

    pub(super) fn resolve_vector(&self, input: &GazeInput) -> (f32, f32) {
        let scale = crate::geom::safe_scale(input.scale);
        match self.target {
            GazeTarget::Rest => (0.0, 0.0),
            GazeTarget::Cursor => input
                .cursor
                .map(|c| look_vector(c, input.anchor, scale))
                .unwrap_or((0.0, 0.0)),
            GazeTarget::ActiveWindow => input
                .active_window
                .map(|r| {
                    let cx =
                        r.x.saturating_add(r.w / 2)
                            .saturating_add((r.w as f32 * self.window_bias.0) as i32);
                    let cy =
                        r.y.saturating_add(r.h / 2)
                            .saturating_add((r.h as f32 * self.window_bias.1) as i32);
                    look_vector(Point::new(cx, cy), input.anchor, scale)
                })
                .unwrap_or((0.0, 0.0)),
            GazeTarget::Ambient => self.ambient_dir,
            GazeTarget::Action => {
                let fwd = if input.facing_left { -0.18 } else { 0.18 };
                (fwd, 0.0)
            }
            GazeTarget::External(p) => look_vector(p, input.anchor, scale),
        }
    }

    pub(super) fn rand_range(&mut self, min: u64, max: u64) -> u64 {
        let span = max.saturating_sub(min).saturating_add(1);
        min + (self.next_rand() % span)
    }

    pub(super) fn next_rand(&mut self) -> u64 {
        crate::xorshift64(&mut self.rng)
    }
}

pub(super) fn look_vector(target: Point, anchor: Point, scale: f32) -> (f32, f32) {
    let s = crate::geom::safe_scale(scale);
    let dx = target.x as f32 - anchor.x as f32;
    let dy = target.y as f32 - anchor.y as f32;
    (
        (dx / (GAZE_RANGE_X * s)).clamp(-1.0, 1.0),
        (dy / (GAZE_RANGE_Y * s)).clamp(-1.0, 1.0),
    )
}

pub(super) fn lerp_pair(from: (f32, f32), to: (f32, f32), alpha: f32) -> (f32, f32) {
    (
        from.0 + (to.0 - from.0) * alpha,
        from.1 + (to.1 - from.1) * alpha,
    )
}
