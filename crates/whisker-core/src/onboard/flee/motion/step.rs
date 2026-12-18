//! 第二幕惊逃各运动子阶段（蓄力、奔跑、急刹、跳跃与落地缓冲）的逐帧积分推进。

use crate::{geom::Point, sound::SoundCue};

use super::{
    CrouchNext, FleeCtx, FleeMotion, FleeState, FleeTick, Hop, LAND_MS, SKID_DECEL_LOGICAL,
    SKID_MAX_MS, SKID_MIN_MS, SPRINT_ACCEL_LOGICAL, SPRINT_START_VX_LOGICAL,
};

impl FleeState {
    pub(in crate::onboard::flee) fn step_motion(
        &mut self,
        motion: FleeMotion,
        dt: u64,
        ctx: FleeCtx,
        bounds: (i32, i32, i32, i32),
        scale: f32,
        out: &mut FleeTick,
    ) {
        let (min_x, max_x, min_y, floor_y) = bounds;
        let phys_dt = (dt as f32 / 1000.0).min(0.25);
        match motion {
            FleeMotion::Crouch {
                elapsed_ms,
                dur_ms,
                next,
            } => {
                let next_ms = elapsed_ms.saturating_add(dt);
                if next_ms < dur_ms {
                    self.motion = Some(FleeMotion::Crouch {
                        elapsed_ms: next_ms,
                        dur_ms,
                        next,
                    });
                    return;
                }
                match next {
                    CrouchNext::Sprint { target_x, dir } => {
                        let max_vx = self.sprint_max_vx(scale);
                        out.facing_left = Some(dir < 0.0);
                        out.sound = Some((SoundCue::Jump, 0.58));
                        self.motion = Some(FleeMotion::Sprint {
                            x: ctx.cur_pos.x as f32,
                            vx: dir * (SPRINT_START_VX_LOGICAL * scale).min(max_vx),
                            dir,
                            target_x,
                            max_vx,
                            stride_phase: 0.0,
                        });
                    }
                    CrouchNext::Hop { vx, arc_px } => {
                        out.facing_left = Some(vx < 0.0);
                        out.sound = Some((SoundCue::Jump, 0.70));
                        self.motion = Some(FleeMotion::Hop(Hop::launch_clamped(
                            ctx.cur_pos,
                            vx,
                            arc_px,
                            floor_y,
                            scale,
                        )));
                    }
                }
            }
            FleeMotion::Sprint {
                mut x,
                mut vx,
                dir,
                target_x,
                max_vx,
                mut stride_phase,
            } => {
                let accel = SPRINT_ACCEL_LOGICAL * scale;
                vx = (vx + dir * accel * phys_dt).clamp(-max_vx, max_vx);
                let step_x = x + vx * phys_dt;
                let clamped_x = step_x.clamp(min_x as f32, max_x as f32);
                let hit_edge = (clamped_x <= min_x as f32 && dir < 0.0)
                    || (clamped_x >= max_x as f32 && dir > 0.0);
                let dist_to_target = (target_x as f32 - clamped_x) * dir;
                let brake_dist = (vx * vx) / (2.0 * SKID_DECEL_LOGICAL * scale) + 6.0 * scale;
                stride_phase += (vx.abs() / (scale * 24.0)) * phys_dt;
                x = clamped_x;
                let next_pt = Point::new(x.round() as i32, floor_y);
                if next_pt != ctx.cur_pos {
                    out.pos = Some(next_pt);
                }
                if hit_edge || dist_to_target <= brake_dist {
                    let v0 = vx.abs();
                    if v0 > 60.0 * scale && !hit_edge {
                        let dur_ms = ((v0 / (SKID_DECEL_LOGICAL * scale)) * 1000.0)
                            .round()
                            .clamp(SKID_MIN_MS as f32, SKID_MAX_MS as f32)
                            as u64;
                        self.motion = Some(FleeMotion::Skid {
                            x,
                            vx,
                            v0_abs: v0,
                            elapsed_ms: 0,
                            dur_ms,
                        });
                    } else {
                        self.motion = None;
                        self.rest_ms = 0;
                        out.speech = Some(self.land_line());
                    }
                } else {
                    self.motion = Some(FleeMotion::Sprint {
                        x,
                        vx,
                        dir,
                        target_x,
                        max_vx,
                        stride_phase,
                    });
                }
            }
            FleeMotion::Skid {
                mut x,
                mut vx,
                v0_abs,
                elapsed_ms,
                dur_ms,
            } => {
                let next_ms = elapsed_ms.saturating_add(dt);
                let decel = v0_abs / (dur_ms.max(1) as f32 / 1000.0);
                let sign = vx.signum();
                let new_speed = (vx.abs() - decel * phys_dt).max(0.0);
                let avg_vx = sign * 0.5 * (vx.abs() + new_speed);
                x = (x + avg_vx * phys_dt).clamp(min_x as f32, max_x as f32);
                vx = sign * new_speed;
                let next_pt = Point::new(x.round() as i32, floor_y);
                if next_pt != ctx.cur_pos {
                    out.pos = Some(next_pt);
                }
                if next_ms >= dur_ms || new_speed < 4.0 * scale {
                    self.motion = None;
                    self.rest_ms = 0;
                    out.speech = Some(self.land_line());
                } else {
                    self.motion = Some(FleeMotion::Skid {
                        x,
                        vx,
                        v0_abs,
                        elapsed_ms: next_ms,
                        dur_ms,
                    });
                }
            }
            FleeMotion::Hop(mut hop) => {
                let (next_pt, landed) = hop.step(dt, min_x, max_x, min_y, floor_y, scale);
                if next_pt != ctx.cur_pos {
                    out.pos = Some(next_pt);
                }
                if landed {
                    out.sound = Some((SoundCue::Land, 0.65));
                    out.speech = Some(self.land_line());
                    self.motion = Some(FleeMotion::Land {
                        x: hop.x,
                        vx: hop.vx * 0.25,
                        elapsed_ms: 0,
                        dur_ms: LAND_MS,
                    });
                } else {
                    self.motion = Some(FleeMotion::Hop(hop));
                }
            }
            FleeMotion::Land {
                mut x,
                mut vx,
                elapsed_ms,
                dur_ms,
            } => {
                let next_ms = elapsed_ms.saturating_add(dt);
                x = (x + vx * phys_dt).clamp(min_x as f32, max_x as f32);
                vx *= (1.0 - phys_dt * 12.0).max(0.0);
                let next_pt = Point::new(x.round() as i32, floor_y);
                if next_pt != ctx.cur_pos {
                    out.pos = Some(next_pt);
                }
                if next_ms >= dur_ms {
                    self.motion = None;
                    self.rest_ms = 0;
                } else {
                    self.motion = Some(FleeMotion::Land {
                        x,
                        vx,
                        elapsed_ms: next_ms,
                        dur_ms,
                    });
                }
            }
        }
    }
}
