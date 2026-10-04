//! `World` 的帧率节拍调度、原始/平滑姿态与 2D 骨骼输出及只读状态访问器。

use super::*;

impl World {
    /// 动画帧的间隔：动作、拖拽、坠落、落地特效、骨架回弹、开箱与眨眼 60fps，醒着待机 30fps，深睡 12fps。
    pub(super) fn frame_interval(&self) -> u64 {
        if self.onboard.is_some()
            || self.dragging
            || self.fall_target_y.is_some()
            || self.landing_fx_ms.is_some()
            || self.behavior.is_animated()
            || self.cover.is_animating(self.last_tick)
            || self.rig_blender.is_settling()
        {
            ANIM_FRAME_MS
        } else if self.anim.is_blinking() {
            BLINK_FRAME_MS
        } else if self.behavior.current == Behavior::Sleep {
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

    /// 未经平滑的目标姿态：呼吸、眨眼、视线来自动画层，开箱或行为层提供动作，拖拽悬空、坠落、落地地面与捂眼叠加在最上层。
    pub(super) fn raw_pose(&self, now: MonoMs) -> crate::pose::Pose {
        if let Some(ob) = &self.onboard {
            return ob.pose(&self.anim.pose(now));
        }
        let mut pose = self.behavior.pose(now, &self.anim.pose(now));
        pose.collar = self.collar;
        if self.dragging {
            pose.mode = crate::pose::BodyMode::Stand;
            pose.prop = crate::pose::Prop::None;
            pose.dangle = 1.0;
            pose.spine_arch = -0.18;
            pose.body_tilt = 0.0;
            pose.body_squash = 1.06;
            pose.body_dx = 0.0;
            pose.body_dy = 0.0;
            pose.head_dx = 0.0;
            pose.head_dy = -2.0;
            pose.head_tilt = 0.0;
            pose.head_dip = 0.0;
            pose.hind_antenna = 0.0;
            pose.tongue_out = 0.0;
            pose.leg_dx = [0.0; 4];
            pose.leg_lift = [0.0; 4];
            pose.paw_lift = [0.0; 2];
            pose.eye_open = 1.0;
            pose.ear_l = -14.0;
            pose.ear_r = -14.0;
            pose.paw_spread = 0.55;
            pose.pupil_scale = 1.22;
            pose.emotion = crate::pose::Emotion::Curious;
            pose.cover_eyes = 0.0;
            pose.cover_peek = 0.0;
            return pose;
        }
        if self.fall_target_y.is_some() {
            pose.mode = crate::pose::BodyMode::Stand;
            pose.prop = crate::pose::Prop::None;
            pose.dangle = 0.72;
            pose.spine_arch = -0.15;
            pose.body_squash = 1.12;
            pose.body_dy = -3.0;
            pose.head_dy = -2.0;
            pose.head_dip = 0.0;
            pose.hind_antenna = 0.0;
            pose.tongue_out = 0.0;
            pose.eye_open = 1.0;
            pose.ear_l = -18.0;
            pose.ear_r = -18.0;
            pose.tail_lift = 24.0;
            pose.paw_spread = 0.8;
            pose.pupil_scale = 1.28;
            pose.emotion = crate::pose::Emotion::Curious;
            return pose;
        }
        if let Some(ms) = self.landing_fx_ms {
            let t = ms as f32;
            // 落地瞬间显现临时地面，短暂停留后柔和渐隐消失；扬尘在前 420ms 散开。
            let ground_alpha = if t < 80.0 {
                t / 80.0
            } else if t < 380.0 {
                1.0
            } else {
                (1.0 - (t - 380.0) / 570.0).clamp(0.0, 1.0)
            };
            let dust = (1.0 - t / 420.0).clamp(0.0, 1.0) * self.landing_impact;
            pose.ground_alpha = ground_alpha;
            pose.landing_dust = dust;
        }
        if self.cover.is_active() {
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
        }
        pose
    }

    /// 这一刻的姿态：若刚经过本拍 `Tick`，返回平滑过渡后的连续姿态，否则返回原始目标姿态。
    pub fn pose(&self, now: MonoMs) -> crate::pose::Pose {
        if let Some((at, smoothed)) = self.smoothed_pose
            && at == now
        {
            return smoothed;
        }
        self.raw_pose(now)
    }

    /// 这一刻的 2D 骨骼姿态：跨站/坐/趴连续弹簧混合后的结果。
    pub fn rig_pose(&self, now: MonoMs) -> crate::rig::RigPose {
        if let Some((at, rig)) = self.current_rig
            && at == now
        {
            return rig;
        }
        crate::rig::RigPose::from_pose(&self.pose(now))
    }

    /// 设定或清除外部注视目标（如开箱铭牌或指定点）。
    pub fn look_at(&mut self, target: Option<Point>) {
        self.explicit_look = target;
        self.sync_external_gaze();
    }

    /// 当前感知到的同机同伴猫列表。
    pub fn peers(&self) -> &[PeerCat] {
        &self.peers
    }

    /// 此刻的注视目标种类。
    pub fn gaze_target(&self) -> GazeTarget {
        self.gaze.target()
    }

    /// 此刻的输密码捂眼阶段。
    pub fn cover_phase(&self) -> CoverPhase {
        self.cover.phase()
    }

    /// 猫此刻在做什么。
    pub fn behavior(&self) -> Behavior {
        self.behavior.current
    }

    /// 当前脖子上的饰品/名牌。
    pub fn collar(&self) -> crate::pose::Collar {
        self.collar
    }

    /// 更换脖子上的饰品/名牌。
    pub fn set_collar(&mut self, collar: crate::pose::Collar) {
        self.collar = collar;
    }

    /// 当前自主散步频率。
    pub fn wander(&self) -> crate::behavior::WanderFrequency {
        self.behavior.wander()
    }

    /// 更新自主散步频率。
    pub fn set_wander(&mut self, mode: crate::behavior::WanderFrequency) {
        self.behavior.set_wander(mode);
    }
}
