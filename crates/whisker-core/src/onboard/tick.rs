//! 开箱五幕状态机的单调时钟步进与位置线性插值。

use crate::{
    geom::{Point, Rect},
    sound::SoundCue,
    time::MonoMs,
};

use super::{
    BEAT_PASSED_MS, BEAT_SHORT_MS, CALM_LAND_MS, CALM_LOOK_MS, FleeCtx, IDLE_SKIP_MS, OnboardAct,
    OnboardState, OnboardStep, SETTLE_PEEK_MS, SETTLE_STRETCH_MS, SETTLE_WALK_MS, layout,
};

impl OnboardState {
    /// 推进一拍单调时钟。
    pub fn tick(
        &mut self,
        now: MonoMs,
        cursor: Option<Point>,
        area: Rect,
        size: Point,
        scale: f32,
    ) -> OnboardStep {
        let dt = self
            .last_mono
            .map(|last| now.0.saturating_sub(last.0))
            .unwrap_or(0)
            .min(500);
        self.last_mono = Some(now);
        if self.paused || dt == 0 {
            return OnboardStep::default();
        }
        self.act_ms = self.act_ms.saturating_add(dt);
        self.nameplate.tick(
            dt,
            self.act == OnboardAct::Nameplate && self.outro_ms.is_none(),
        );

        let mut step = OnboardStep::default();
        match self.act {
            OnboardAct::Package => {
                let pt = self
                    .package
                    .tick(dt, self.box_pos, cursor, area, size, scale);
                if let Some(left) = pt.facing_left {
                    self.facing_left = left;
                }
                if let Some(pos) = pt.pos {
                    self.cur_pos = pos;
                    step.move_to = Some(pos);
                }
                if pt.sound.is_some() {
                    step.sound = pt.sound;
                }
                if pt.enter_flee {
                    self.enter_act(OnboardAct::Flee, cursor, area, size, Some(&mut step));
                }
            }
            OnboardAct::Flee => {
                let ctx = FleeCtx {
                    cur_pos: self.cur_pos,
                    cursor,
                    area,
                    size,
                    scale,
                };
                let ft = self.flee.tick(self.act_ms, dt, ctx);
                if let Some(left) = ft.facing_left {
                    self.facing_left = left;
                }
                if let Some(pos) = ft.pos {
                    self.cur_pos = pos;
                    step.move_to = Some(pos);
                }
                if let Some(line) = ft.speech {
                    self.speech = Some(line.to_string());
                }
                if ft.sound.is_some() {
                    step.sound = ft.sound;
                }
                if ft.calm {
                    self.enter_act(OnboardAct::Calm, cursor, area, size, Some(&mut step));
                }
            }
            OnboardAct::Calm => {
                let ground_y = self.box_pos.y;
                if self.act_ms < CALM_LOOK_MS {
                    if self.move_start.y < ground_y {
                        let u = (self.act_ms as f32 / CALM_LAND_MS as f32).clamp(0.0, 1.0);
                        let ny = f64::from(self.move_start.y)
                            + f64::from(ground_y - self.move_start.y) * f64::from(u * u);
                        let land_x = layout::clamp_x(area, size, self.move_start.x);
                        self.move_start.x = land_x;
                        let next = Point::new(land_x, ny.round() as i32);
                        if next != self.cur_pos {
                            self.cur_pos = next;
                            step.move_to = Some(next);
                        }
                        if u >= 1.0 {
                            self.move_start.y = ground_y;
                        }
                    } else {
                        let next =
                            Point::new(layout::clamp_x(area, size, self.cur_pos.x), ground_y);
                        if next != self.cur_pos {
                            self.cur_pos = next;
                            self.move_start = next;
                            step.move_to = Some(next);
                        }
                    }
                    if let Some(c) = cursor {
                        self.facing_left = c.x < self.cur_pos.x + size.x / 2;
                    }
                } else {
                    let next = Point::new(layout::clamp_x(area, size, self.cur_pos.x), ground_y);
                    if next != self.cur_pos {
                        self.cur_pos = next;
                        step.move_to = Some(next);
                    }
                    self.move_start = next;
                    self.calmed = true;
                    if !self.replay {
                        step.progress = Some(self.progress_flags(false));
                    }
                    self.enter_act(OnboardAct::Nameplate, cursor, area, size, Some(&mut step));
                }
            }
            OnboardAct::Nameplate => {
                if let Some(outro) = self.outro_ms {
                    let next = outro.saturating_add(dt);
                    self.outro_ms = Some(next);
                    if next >= BEAT_SHORT_MS {
                        self.enter_act(OnboardAct::Call, cursor, area, size, Some(&mut step));
                    }
                } else {
                    self.idle_ms = self.idle_ms.saturating_add(dt);
                    if self.idle_ms >= IDLE_SKIP_MS {
                        self.finish_name_skip(&mut step);
                    }
                }
            }
            OnboardAct::Call => {
                if let Some(outro) = self.outro_ms {
                    let next = outro.saturating_add(dt);
                    self.outro_ms = Some(next);
                    let wait = if self.signal >= 0.5 {
                        BEAT_PASSED_MS
                    } else {
                        BEAT_SHORT_MS
                    };
                    if next >= wait {
                        self.enter_act(OnboardAct::Settle, cursor, area, size, Some(&mut step));
                    }
                } else if !self.call_busy {
                    self.idle_ms = self.idle_ms.saturating_add(dt);
                    if self.idle_ms >= IDLE_SKIP_MS {
                        self.finish_call_skip(&mut step);
                    }
                }
            }
            OnboardAct::Settle => {
                if self.act_ms < SETTLE_WALK_MS {
                    let t = self.act_ms as f32 / SETTLE_WALK_MS as f32;
                    self.move_lerp(self.nest, t, &mut step);
                } else if self.act_ms < SETTLE_PEEK_MS {
                    if self.cur_pos != self.nest {
                        self.cur_pos = self.nest;
                        step.move_to = Some(self.nest);
                    }
                    if self.speech.is_none() {
                        let line = if self.has_llm {
                            format!("{}，今天开始就住在这里啦。", self.name)
                        } else {
                            format!("{}，先这样住下啦。", self.name)
                        };
                        self.speech = Some(line);
                    }
                } else if self.act_ms < SETTLE_STRETCH_MS {
                    // 伸懒腰
                } else {
                    if !self.replay {
                        step.progress = Some(self.progress_flags(true));
                    }
                    step.sound = Some((SoundCue::Chime, 0.80));
                    step.finished = true;
                }
            }
        }
        step
    }

    fn move_lerp(&mut self, target: Point, t: f32, step: &mut OnboardStep) {
        let t = f64::from(t.clamp(0.0, 1.0));
        let nx =
            f64::from(self.move_start.x) + (f64::from(target.x) - f64::from(self.move_start.x)) * t;
        let ny =
            f64::from(self.move_start.y) + (f64::from(target.y) - f64::from(self.move_start.y)) * t;
        let next = Point::new(nx.round() as i32, ny.round() as i32);
        if next != self.cur_pos {
            self.cur_pos = next;
            step.move_to = Some(next);
        }
    }
}
