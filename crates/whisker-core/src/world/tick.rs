//! `World` 的单拍推进：更新开箱、捂眼、行为、朝向、注视、落地特效与骨骼惯性混合。

use super::*;

impl World {
    pub(super) fn tick(&mut self, now: MonoMs) -> Vec<Effect> {
        let prev_tick_at = self.last_tick_at;
        let (diff_ms, step_dt_ms, facing_dt_ms) = match prev_tick_at {
            Some(prev) if now.0 >= prev.0 => {
                let diff = now.0.saturating_sub(prev.0);
                self.last_tick = now;
                self.last_tick_at = Some(now);
                (diff, diff.min(60_000), diff.min(250))
            }
            None => {
                self.last_tick = now;
                self.last_tick_at = Some(now);
                (0, 0, 0)
            }
            Some(_) => (0, 0, 0),
        };
        let dt_ms = step_dt_ms as f32;
        self.bump_mono(now);
        if self.depart.is_some() {
            let _ = self.tick_quick_timer(now);
            let _ = self.tick_milestone_eggs(now);
        }
        if let Some(depart) = self.depart.as_mut() {
            if depart.tick(now, facing_dt_ms) {
                if let Some(done) = self.depart.take() {
                    return self.quit(done.reason());
                }
                return Vec::new();
            }
            let sp = depart.stage_prop();
            self.stage_prop.set_direct(sp);
            let target = self.raw_pose(now).sanitized();
            let mut rig = crate::rig::RigPose::from_pose(&target);
            rig.stage_prop = Some(sp);
            self.current_rig = Some((now, rig));
            return vec![Effect::Present];
        }
        if step_dt_ms > 0 {
            self.tick_affect_modulated(step_dt_ms);
        }
        self.decay_platform_sway(dt_ms);
        let mut onboard_effects = Vec::new();
        if self.onboard.is_some() {
            let cursor = self.cursor.or(self.perception.cursor);
            let area = self.area();
            let size = self.size;
            let scale = self.scale;
            let step = self
                .onboard
                .as_mut()
                .map(|ob| ob.tick(now, cursor, area, size, scale))
                .unwrap_or_default();
            onboard_effects = self.apply_onboard_step(step, now);
        }
        self.cover.tick(now);
        self.sync_password_cover(now);
        let pomodoro_effects = self.tick_pomodoro(now);
        let mut laser_effects = self.tick_laser_pre_step(now, facing_dt_ms);
        let peek_box_effects = self.tick_peek_box(now, facing_dt_ms);
        let treat_effects = self.tick_treat(now, facing_dt_ms);
        let yarn_effects = self.tick_yarn_ball(now, facing_dt_ms);
        let petting_effects = self.tick_petting(now, facing_dt_ms);
        let social_recover_effects =
            if step_dt_ms > 0 && !self.petting.is_comfort_stroking(now, self.on_body) {
                let body = if self.behavior.current == Behavior::Sleep {
                    BodyState::Sleeping
                } else {
                    BodyState::Awake
                };
                self.recover_social_battery(body, step_dt_ms).1
            } else {
                Vec::new()
            };
        let weather_effects = self.tick_weather(now, facing_dt_ms);
        let env_act_effects = self.tick_env_act(now, facing_dt_ms);
        self.tick_pawprints(facing_dt_ms);
        let nest_effects = self.tick_nest(now, facing_dt_ms);
        let peer_skit_effects = self.tick_peer_skit(now, facing_dt_ms);
        let quick_timer_effects = self.tick_quick_timer(now);
        let wind_down_effects = self.tick_wind_down(now);
        self.tick_idle_theater(now, facing_dt_ms);
        self.tick_ritual_cue(now, facing_dt_ms);
        let water_bowl_effects = self.tick_water_bowl(now, facing_dt_ms);
        let breathing_effects = self.tick_breathing(now, step_dt_ms);
        self.tick_plant(facing_dt_ms);
        let hand_play_effects = self.tick_hand_play(now, facing_dt_ms);
        let emergence_effects = self.tick_emergence(now, step_dt_ms);
        if self.has_stationary_activity_lock() {
            self.win_vel[0] = 0.0;
            self.win_accel[0] = 0.0;
            self.behavior.set_stationary_activity_lock(true);
            self.behavior.hold_stationary(now);
        } else {
            self.behavior.set_stationary_activity_lock(false);
        }
        let action_effects = if self.onboard.is_none()
            && !self.peek_box_active()
            && !self.treat_active()
            && !self.scratch_break_active()
            && !self.nest_occupied()
        {
            let (mut fx, flavor) = self.step_actions(now);
            if let Some(cue) = flavor
                && let Some(speak) = self.try_emit_flavor(cue, now)
            {
                fx.push(speak);
            }
            fx
        } else {
            Vec::new()
        };
        laser_effects.extend(self.tick_laser_post_step(now));
        let milestone_egg_effects = self.tick_milestone_eggs(now);
        self.sync_external_gaze();
        self.anim.advance(now);
        let can_face_cursor = self.perception.input_available
            && !self.cover.is_active()
            && !self.perception.password_focus
            && self.onboard.is_none()
            && !self.behavior.has_heading();
        if can_face_cursor && let Some(cursor) = self.cursor.or(self.perception.cursor) {
            let anchor = Point::new(
                self.pos.x.saturating_add(self.size.x / 2),
                self.head_center().y,
            );
            self.anim
                .update_facing(cursor, anchor, self.scale, facing_dt_ms);
        } else {
            self.anim.pause_facing(facing_dt_ms);
        }
        self.sync_facing();
        let cover_visible = self.cover.is_covering() && !self.behavior.is_physical();
        let (action_default, allow_near_cursor) = self.behavior.action_gaze_hint();
        let gaze = self.gaze.tick(GazeInput {
            now,
            anchor: self.head_center(),
            cursor: self.cursor.or(self.perception.cursor),
            cursor_speed: self.perception.cursor_speed,
            active_window: self.perception.focus_rect,
            presence: self.perception.presence,
            override_mode: self.behavior.gaze_override(now),
            input_available: self.perception.input_available,
            covering_eyes: cover_visible || self.perception.password_focus,
            mode: self.gaze_mode,
            scale: self.scale,
            action_default,
            allow_near_cursor,
            facing_left: self.behavior.facing_left,
        });
        self.anim.set_gaze(gaze);
        if let Some(ms) = self.landing_fx_ms
            && diff_ms > 0
        {
            let max_ms = match self.landing_fx_surface {
                LandingSurface::Ground => LANDING_FX_GROUND_MS,
                LandingSurface::Window => LANDING_FX_WINDOW_MS,
            };
            let next = ms.saturating_add(diff_ms);
            if next >= max_ms {
                self.landing_fx_ms = None;
            } else {
                self.landing_fx_ms = Some(next);
            }
        }
        let mut drag_shake_effects = Vec::new();
        let world_accel = if prev_tick_at.is_some() && dt_ms <= 0.0 {
            [0.0, 0.0]
        } else {
            let accel = if dt_ms > 0.5 && dt_ms < POSE_SNAP_GAP_MS as f32 {
                let dt = (dt_ms / 1000.0).max(0.004);
                let scale = safe_scale(self.scale);
                let inst_vx =
                    (i64::from(self.pos.x) - i64::from(self.prev_pos.x)) as f32 / scale / dt;
                let inst_vy =
                    (i64::from(self.pos.y) - i64::from(self.prev_pos.y)) as f32 / scale / dt;
                // 先对速度做低通滤波再求差分，并对加速度加死区与二级滤波，抑制 1px 拖拽抖动与消息分桶毛刺。
                let prev_vx = self.win_vel[0];
                let prev_vy = self.win_vel[1];
                let vel_alpha = 1.0 - (-dt * 12.0).exp();
                let next_vx = prev_vx + (inst_vx - prev_vx) * vel_alpha;
                let next_vy = prev_vy + (inst_vy - prev_vy) * vel_alpha;
                self.win_vel = [next_vx, next_vy];
                let deadzone = |v: f32| {
                    let dz = if self.behavior.is_held() { 35.0 } else { 60.0 };
                    if v.abs() < dz { 0.0 } else { v }
                };
                let max_accel = if self.behavior.is_held() {
                    1800.0
                } else {
                    1400.0
                };
                let raw_ax = deadzone(((next_vx - prev_vx) / dt).clamp(-max_accel, max_accel));
                let raw_ay = deadzone(((next_vy - prev_vy) / dt).clamp(-max_accel, max_accel));
                let accel_alpha = 1.0 - (-dt * 12.0).exp();
                self.win_accel[0] += (raw_ax - self.win_accel[0]) * accel_alpha;
                self.win_accel[1] += (raw_ay - self.win_accel[1]) * accel_alpha;
                // 拎起拖拽时叠加「速度空气拖曳 + 急停/反向加速度」双分量，匀速横拖有持续后飘滞后、急停有清晰过冲回荡。
                if self.behavior.is_held() {
                    let drag_ax = (self.win_vel[0] * 1.35).clamp(-1200.0, 1200.0);
                    let drag_ay = (self.win_vel[1] * 0.90).clamp(-900.0, 900.0);
                    [
                        (drag_ax + self.win_accel[0] * 0.85).clamp(-1800.0, 1800.0),
                        (drag_ay + self.win_accel[1] * 0.70).clamp(-1800.0, 1800.0),
                    ]
                } else {
                    [self.win_accel[0] * 0.20, self.win_accel[1] * 0.20]
                }
            } else {
                self.win_vel = [0.0, 0.0];
                self.win_accel = [0.0, 0.0];
                [0.0, 0.0]
            };
            self.prev_pos = self.pos;
            if self.onboard.is_none()
                && !cover_visible
                && !self.perception.password_focus
                && self
                    .behavior
                    .step_drag_shake(now, facing_dt_ms, self.win_accel)
            {
                self.apply_modulated_affect(crate::affect::AffectChannel::Fear, 0.18);
                drag_shake_effects =
                    self.apply_trust_event(crate::stats::bonding::TrustEvent::DragShake, now);
            }
            accel
        };
        let target = self.raw_pose(now).sanitized();
        let desired_prop = if let Some(param) = self.peek_box_prop_param() {
            Some((PropKind::PeekBox, param))
        } else if let Some(treat_prop) = self.treat_prop_param() {
            Some(treat_prop)
        } else if let Some(scratch_prop) = self.scratch_prop_param() {
            Some(scratch_prop)
        } else if let Some(nest_prop) = self.nest_prop_param() {
            Some(nest_prop)
        } else {
            PropKind::from_prop(target.prop).map(|kind| (kind, 0.0))
        };
        let active_prop = if prev_tick_at.is_none() {
            // 首帧跳过入场渐显，避免睡在窝里启动时第一帧缺窝。
            self.stage_prop.sync(desired_prop, 250.0)
        } else if dt_ms > 0.0 {
            self.stage_prop.sync(desired_prop, dt_ms)
        } else {
            self.stage_prop.current()
        };
        let make_rig_target = || {
            let mut rig_target = crate::rig::RigPose::from_pose(&target);
            rig_target.stage_prop = active_prop;
            if cover_visible || self.perception.password_focus {
                rig_target.gaze_x = 0.0;
                rig_target.gaze_y = 0.0;
                rig_target.gaze_screen_x = 0.0;
            }
            rig_target
        };
        if prev_tick_at.is_some() && dt_ms <= 0.0 {
            if self.current_rig.is_none() {
                self.current_rig = Some((now, make_rig_target()));
            }
        } else {
            let blended_rig =
                self.rig_blender
                    .step_with_forces(make_rig_target(), dt_ms, world_accel);
            self.current_rig = Some((now, blended_rig));
        }
        let boundary_effects = self.tick_respect_boundary(now);
        let mut effects = onboard_effects;
        effects.extend(drag_shake_effects);
        effects.extend(boundary_effects);
        effects.extend(pomodoro_effects);
        effects.extend(laser_effects);
        effects.extend(peek_box_effects);
        effects.extend(treat_effects);
        effects.extend(yarn_effects);
        effects.extend(petting_effects);
        effects.extend(social_recover_effects);
        effects.extend(weather_effects);
        effects.extend(env_act_effects);
        effects.extend(nest_effects);
        effects.extend(peer_skit_effects);
        effects.extend(quick_timer_effects);
        effects.extend(wind_down_effects);
        effects.extend(water_bowl_effects);
        effects.extend(breathing_effects);
        effects.extend(hand_play_effects);
        effects.extend(emergence_effects);
        effects.extend(action_effects);
        effects.extend(milestone_egg_effects);
        effects.extend(self.sync_click_through());
        effects.push(Effect::Present);
        effects
    }

    /// 运行时最近一次注入的本地小时（`0..=23`；未注入时为 `None`）。
    pub fn local_hour(&self) -> Option<u8> {
        self.behavior.local_hour()
    }

    /// 当前生效的昼夜节律时段（未注入时为 `DayPhase::Neutral`）。
    pub fn day_phase(&self) -> crate::behavior::DayPhase {
        self.behavior.day_phase()
    }

    /// 结合昼夜节律后的有效清醒预算（毫秒）。
    pub fn effective_awake_budget_ms(&self) -> u64 {
        self.behavior.effective_awake_budget_ms()
    }
}
