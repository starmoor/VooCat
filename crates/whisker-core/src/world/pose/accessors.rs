//! `World` 的骨骼输出、遮挡查询、微动作触发与只读状态访问器。

use super::*;

impl World {
    /// 最近一次真正推进 `tick` 的单调时刻（尚未步进或刚重置时为 `None`）。
    pub fn last_tick(&self) -> Option<MonoMs> {
        self.last_tick_at
    }

    /// 这一刻的 2D 骨骼姿态：跨站/坐/趴连续弹簧混合后的结果。
    /// 若 `now` 与最近一次 `tick` 不同（如倒退 `Tick` 或尚未步进），回退到未混合的即时目标骨骼。
    /// 统一接通 `self.physique()` 体型比例，并在 `Affect` 非平静时施加克制的耳眼/瞳孔/炸毛调制。
    pub fn rig_pose(&self, now: MonoMs) -> crate::rig::RigPose {
        let mut rig = if let Some((at, rig)) = self.current_rig
            && at == now
        {
            rig
        } else {
            let mut rig = crate::rig::RigPose::from_pose(&self.pose(now));
            if let Some(sp) = self.stage_prop.current() {
                rig.stage_prop = Some(sp);
            }
            rig
        };
        rig.physique = self.physique().sanitized();
        self.apply_affect_rig_modulation(&mut rig);
        rig
    }

    /// 瞬时情绪 `Affect` 非平静时（任一通道 `> 0.08`），对 `RigPose` 耳朵、眉眼、瞳孔与炸毛做克制实时调制。
    /// 平静态（三通道 `<= 0.08`）零扰动，保证默认视觉快照严格 0-diff。
    fn apply_affect_rig_modulation(&self, rig: &mut crate::rig::RigPose) {
        const AFFECT_RIG_DEADZONE: f32 = 0.08;
        let a = self.affect.sanitized();
        if a.joy <= AFFECT_RIG_DEADZONE
            && a.fear <= AFFECT_RIG_DEADZONE
            && a.anger <= AFFECT_RIG_DEADZONE
        {
            return;
        }
        let ramp =
            |v: f32| ((v - AFFECT_RIG_DEADZONE) / (1.0 - AFFECT_RIG_DEADZONE)).clamp(0.0, 1.0);
        let j = ramp(a.joy);
        let f = ramp(a.fear);
        let g = ramp(a.anger);

        let fix = |v: f32, def: f32, lo: f32, hi: f32| {
            if v.is_finite() { v.clamp(lo, hi) } else { def }
        };

        let ear_delta = 4.5 * j - 16.0 * f - 14.0 * g;
        rig.ear_l = fix(rig.ear_l + ear_delta, 0.0, -90.0, 90.0);
        rig.ear_r = fix(rig.ear_r - ear_delta, 0.0, -90.0, 90.0);
        rig.lower_lid = fix(rig.lower_lid + 0.22 * j, 0.0, 0.0, 1.0);
        rig.blush = fix(rig.blush + 0.18 * j, 0.0, 0.0, 1.0);
        rig.brow_press = fix(rig.brow_press + 0.24 * g, 0.0, -1.0, 1.0);
        rig.brow_tilt = fix(rig.brow_tilt + 0.26 * g - 0.18 * f, 0.0, -1.0, 1.0);
        rig.pupil_scale = fix(rig.pupil_scale + 0.24 * f - 0.18 * g, 1.0, 0.28, 1.4);
        rig.fur_puff = fix(rig.fur_puff + 0.32 * f + 0.22 * g, 0.0, 0.0, 1.0);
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
