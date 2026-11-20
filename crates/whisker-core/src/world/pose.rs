//! `World` 的帧率节拍调度、原始目标姿态与 2D 骨骼输出及只读状态访问器。

use super::*;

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
        let mut pose = self.behavior.pose(now, &self.anim.pose(now));
        pose.collar = self.collar;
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
        }
        pose
    }

    /// 这一刻的目标姿态（连续平滑由 `rig_pose` 的骨骼混合器统一负责）。
    pub fn pose(&self, now: MonoMs) -> crate::pose::Pose {
        self.raw_pose(now).sanitized()
    }

    /// 最近一次真正推进 `tick` 的单调时刻（尚未步进或刚重置时为 `None`）。
    pub fn last_tick(&self) -> Option<MonoMs> {
        self.last_tick_at
    }

    /// 这一刻的 2D 骨骼姿态：跨站/坐/趴连续弹簧混合后的结果。
    /// 若 `now` 与最近一次 `tick` 不同（如倒退 `Tick` 或尚未步进），回退到未混合的即时目标骨骼。
    pub fn rig_pose(&self, now: MonoMs) -> crate::rig::RigPose {
        if let Some((at, rig)) = self.current_rig
            && at == now
        {
            return rig;
        }
        let mut rig = crate::rig::RigPose::from_pose(&self.pose(now));
        if let Some(sp) = self.stage_prop.current() {
            rig.stage_prop = Some(sp);
        }
        rig
    }

    /// 当前舞台道具快照（供测试与调试检查生命周期）。
    pub fn stage_prop(&self) -> Option<StageProp> {
        self.stage_prop.current()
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

    /// 导出本机当前可传染动作（仅枚举状态，不含标题或路径）。
    pub fn own_peer_action(&self) -> Option<crate::event::PeerAction> {
        crate::event::PeerAction::from_behavior(self.behavior.current)
    }

    /// 此刻的注视目标种类。
    pub fn gaze_target(&self) -> GazeTarget {
        self.gaze.target()
    }

    /// 当前注视驱动模式。
    pub fn gaze_mode(&self) -> GazeMode {
        self.gaze_mode
    }

    /// 切换注视驱动模式（`Action` 配合动作 / `Cursor` 旧版跟随光标）。
    pub fn set_gaze_mode(&mut self, mode: GazeMode) {
        self.gaze_mode = mode;
    }

    /// 此刻的输密码捂眼阶段。
    pub fn cover_phase(&self) -> CoverPhase {
        self.cover.phase()
    }

    /// 猫此刻在做什么。
    pub fn behavior(&self) -> Behavior {
        self.behavior.current
    }

    /// 当前是否正处于起跳助跑阶段。
    pub fn is_jump_approaching(&self) -> bool {
        self.behavior.is_jump_approaching()
    }

    /// 探头或窗后穿行时返回全部生效的遮挡窗口屏幕矩形及样式（无遮挡时返回空 `Vec`）。
    pub fn window_occluders(&self) -> Vec<crate::behavior::WindowOccluder> {
        if self.depart.is_some()
            || self.onboard.is_some()
            || !self.window_terrain
            || self.do_not_disturb
        {
            return Vec::new();
        }
        let area = self.area();
        self.behavior
            .occluded_windows()
            .into_iter()
            .filter_map(|(surf, style)| {
                let crate::terrain::SurfaceId::WindowTop { id, pid } = surf else {
                    return None;
                };
                crate::terrain::find_floating_window(
                    &self.perception.windows,
                    id,
                    pid,
                    area,
                    self.scale,
                )
                .map(|w| crate::behavior::WindowOccluder {
                    rect: w.rect,
                    style,
                })
            })
            .collect()
    }

    /// 探头或窗后穿行时返回主遮挡窗口屏幕矩形及样式（开箱、关地形或免打扰时为 `None`）。
    pub fn window_occluder(&self) -> Option<crate::behavior::WindowOccluder> {
        self.window_occluders().into_iter().next()
    }

    /// 取出并清空最近一次因对侧贴屏边而拒绝窗后穿行的提示文案。
    pub fn take_pass_reject(&mut self) -> Option<&'static str> {
        self.behavior.take_pass_reject()
    }

    /// 取出并清空最近一次行走被障碍窗挡住或超时中止的原因文案。
    pub fn take_walk_stop_reason(&mut self) -> Option<&'static str> {
        self.behavior.take_walk_stop_reason()
    }

    /// 强制触发单个微动作（绕过冷却与概率，供 `sim-micro` 使用）；若当前主行为不兼容则返回错误。
    pub fn force_micro(
        &mut self,
        id: crate::behavior::MicroId,
        variant: Option<u8>,
    ) -> Result<(), &'static str> {
        self.behavior.force_micro(id, variant)
    }

    /// 探头或窗后穿行时返回遮挡猫身体的窗口屏幕矩形（兼容旧访问器）。
    #[cfg(test)]
    pub fn peek_occluder_rect(&self) -> Option<Rect> {
        self.window_occluder().map(|o| o.rect)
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
