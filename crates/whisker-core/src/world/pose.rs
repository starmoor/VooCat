//! `World` 的帧率节拍调度与原始目标姿态计算。

use super::*;

mod accessors;

impl World {
    /// 动画帧的间隔：动作、拖拽、坠落、落地特效、骨架回弹、随窗稳身、开箱与眨眼 60fps，醒着待机 30fps，深睡 12fps。
    pub(super) fn frame_interval(&self) -> u64 {
        let tier = self.behavior.frame_rate_tier();
        if self.depart.is_some()
            || self.onboard.is_some()
            || self.landing_fx_ms.is_some()
            || tier == FrameRateTier::Full60
            || self.cover.is_animating(self.last_tick)
            || self.stage_prop.is_animating()
            || self.rig_blender.is_settling()
            || self.laser.is_animating()
            || self.peek_box.is_active()
            || self.treat.is_active()
            || self.water_bowl.is_active()
            || self.yarn.is_active()
            || self.weather.is_fading_in()
            || self.env_act.scratch_active()
            || self.pawprints.is_active()
            || self.nest.is_animating()
            || self.breathing_active()
            || self.plant.watered_pulse_active()
            || self.platform_sway.abs() >= super::support::PLATFORM_SWAY_EPS
        {
            ANIM_FRAME_MS
        } else if self.anim.is_blinking() {
            BLINK_FRAME_MS
        } else if tier == FrameRateTier::Sleep12 {
            SLEEP_FRAME_MS
        } else {
            IDLE_FRAME_MS
        }
    }

    /// 光标轮询的间隔。光标贴着窗口时查得勤，让它及时变得可点或可穿透。
    pub(super) fn poll_interval(&self) -> u64 {
        if self.cursor_near() {
            NEAR_POLL_MS
        } else {
            FAR_POLL_MS
        }
    }

    /// 距下一帧的毫秒数，到点是 0。
    pub fn ms_until_frame(&self, last_tick: MonoMs, now: MonoMs) -> u64 {
        MonoMs(last_tick.0.saturating_add(self.frame_interval()))
            .0
            .saturating_sub(now.0)
    }

    /// 距离下一次需要醒来的毫秒数：最晚睡到下一帧，中间每隔一个光标轮询间隔醒一次。
    /// 醒得比帧早是常态，那时只轮询光标；要不要推进节拍由 `tick_due` 说了算。
    pub fn ms_until_wake(&self, last_tick: MonoMs, now: MonoMs) -> u64 {
        self.ms_until_frame(last_tick, now)
            .min(self.poll_interval())
            .max(1)
    }

    /// 现在要不要推进节拍。帧间隔没走完就不推进：光标轮询和窗口消息都会把主循环提前叫醒，
    /// 它们只改状态，不该多画一帧。`last_tick` 为 None 表示还没节拍过。
    pub fn tick_due(&self, last_tick: Option<MonoMs>, now: MonoMs) -> bool {
        last_tick.is_none_or(|last_tick| self.ms_until_frame(last_tick, now) == 0)
    }

    /// 未经平滑的目标姿态：呼吸、眨眼、视线来自动画层，开箱或行为层提供动作（含 `Held`/`Drop`/`Jump` 物理态），落地地面与捂眼叠加在最上层。
    pub(super) fn raw_pose(&self, now: MonoMs) -> crate::pose::Pose {
        if let Some(depart) = &self.depart {
            let mut pose = depart.pose(&self.anim.pose(now));
            pose.collar = self.collar;
            return pose;
        }
        if let Some(ob) = &self.onboard {
            return ob.pose(&self.anim.pose(now));
        }
        if let Some(pose) = self.sample_active_peek_box_pose() {
            return pose;
        }
        if let Some(pose) = self.sample_active_treat_pose() {
            return pose;
        }
        if let Some(pose) = self.sample_active_scratch_pose() {
            return pose;
        }
        if let Some(pose) = self.sample_active_water_bowl_pose() {
            return pose;
        }
        let mut pose = self.behavior.pose(now, &self.anim.pose(now));
        pose.collar = self.collar;
        self.apply_laser_pose(&mut pose);
        if self.can_apply_platform_sway()
            && pose.mode != crate::pose::BodyMode::Lie
            && self.platform_sway.abs() >= super::support::PLATFORM_SWAY_EPS
        {
            let sway = self.platform_sway.clamp(-1.0, 1.0);
            // 窗口右移（sway > 0）时惯性向左倾：朝右（flip=false）为后仰负倾，朝左（flip=true）为前倾正倾。
            let local_lean = if pose.flip { sway } else { -sway };
            let mag = sway.abs();
            pose.body_tilt += local_lean * 6.5;
            pose.body_dx += local_lean * 2.5;
            pose.head_tilt += local_lean * 4.0;
            pose.tail_lift += mag * 10.0;
            pose.tail_wag += local_lean * 8.0;
        }
        if self.behavior.is_airborne() {
            pose.ground_alpha = 0.0;
            pose.landing_dust = 0.0;
        } else if let Some(ms) = self.landing_fx_ms {
            let t = ms as f32;
            pose.landing_surface = self.landing_fx_surface;
            match self.landing_fx_surface {
                LandingSurface::Ground => {
                    // 落地瞬间显现临时地面，短暂停留后柔和渐隐消失；扬尘在前 420ms 散开。
                    pose.ground_alpha = if t < 80.0 {
                        t / 80.0
                    } else if t < 380.0 {
                        1.0
                    } else {
                        (1.0 - (t - 380.0) / 570.0).clamp(0.0, 1.0)
                    };
                    pose.landing_dust = (1.0 - t / 420.0).clamp(0.0, 1.0) * self.landing_impact;
                }
                LandingSurface::Window => {
                    // 窗顶轻落仅 340ms，显示细接触影线与冷白轻触弧，无泥土与扬尘。
                    let env = if t < 45.0 {
                        t / 45.0
                    } else if t < 110.0 {
                        1.0
                    } else {
                        (1.0 - (t - 110.0) / 230.0).clamp(0.0, 1.0)
                    };
                    pose.ground_alpha = env * self.landing_impact.clamp(0.65, 1.0);
                    pose.landing_dust = 0.0;
                }
            }
        }
        if self.cover.is_active() && !self.behavior.is_physical() {
            let (cover_eyes, cover_peek) = self.cover.pose_values(now);
            pose.mode = crate::pose::BodyMode::Sit;
            pose.prop = crate::pose::Prop::None;
            pose.paw_lift = [0.0; 2];
            pose.leg_dx = [0.0; 4];
            pose.leg_lift = [0.0; 4];
            pose.cover_eyes = cover_eyes;
            pose.cover_peek = cover_peek;
            match self.cover.phase() {
                CoverPhase::Covering => {
                    pose.eye_open = 0.0;
                    pose.gaze_x = 0.0;
                    pose.gaze_y = 0.0;
                }
                CoverPhase::Peeking => {
                    pose.eye_open = 1.0;
                }
                CoverPhase::Lowering | CoverPhase::Off => {}
            }
        } else {
            self.apply_expression(&mut pose);
            self.apply_petting_pose(&mut pose);
            self.apply_sunbath_pose(&mut pose);
            self.apply_nest_pose(&mut pose);
            self.apply_breathing_pose(&mut pose);
        }
        pose
    }

    /// 这一刻的目标姿态（连续平滑由 `rig_pose` 的骨骼混合器统一负责）。
    pub fn pose(&self, now: MonoMs) -> crate::pose::Pose {
        self.raw_pose(now).sanitized()
    }
}
