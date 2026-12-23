//! `World` 的公开只读查询、存档快照与恢复以及数值情绪访问接口（发言与提醒见 `speech`）。

mod speech;

use super::*;

impl World {
    /// 感知状态，只读。行为层与认知层从这里拿“现在是什么情况”。
    pub fn perception(&self) -> &Perception {
        &self.perception
    }

    /// 取走心思已经反应过的信号：在场变化、回来、连续工作满刻度、睡眠唤醒这些值得反应的事。
    /// 没给心思看过的留着。解锁这类事来自窗口消息，那一轮多半还没到帧点、没有现状事件，
    /// 这时取走就等于把招呼弄丢了。
    pub fn take_signals(&mut self) -> Vec<Signal> {
        let seen = std::mem::take(&mut self.seen);
        self.signals.drain(..seen).collect()
    }

    pub fn is_done(&self) -> bool {
        self.quit
    }

    /// 是否正处于退出小木门离场演出中。
    pub fn is_departing(&self) -> bool {
        self.depart.is_some()
    }

    /// 连续工作的累计毫秒。
    pub fn work_ms(&self) -> u64 {
        self.perception.work_ms()
    }

    /// 窗口此刻是否让鼠标事件穿透。
    pub fn click_through(&self) -> bool {
        self.click_through
    }

    pub fn work(&self) -> Rect {
        self.work
    }

    /// 窗口所在的那块屏的工作区。窗口中心落在哪块就用哪块，落在屏与屏的缝里取重叠最多的。
    /// 行为层的地面线与夹取都用它，不用并集：并集只是拖动时的活动范围。
    pub fn area(&self) -> Rect {
        pick_area(&self.areas, self.rect()).unwrap_or(self.work)
    }

    pub fn areas(&self) -> &[Rect] {
        &self.areas
    }

    pub fn rect(&self) -> Rect {
        Rect::new(self.pos.x, self.pos.y, self.size.x, self.size.y)
    }

    /// 头部中心在屏幕上的位置。
    pub fn head_center(&self) -> Point {
        // 朝左时整只猫左右镜像，头的横坐标也跟着翻，否则视线与转身都拿错基准。
        let head_x = if self.anim.facing_left() {
            self.size.x.saturating_sub(self.head_offset.x)
        } else {
            self.head_offset.x
        };
        // head_offset 是站姿的头；坐着与趴着头在别处，按形态补上差值。
        let stand = crate::pose::HEAD_CENTER;
        let mode = if self.cover.is_active() && !self.behavior.is_physical() {
            crate::pose::BodyMode::Sit
        } else {
            self.behavior.body_mode(self.last_mono.unwrap_or_default())
        };
        let head = mode.head_center();
        let (dx, dy) = (
            (head.0 - stand.0) * self.scale,
            (head.1 - stand.1) * self.scale,
        );
        let dx = if self.anim.facing_left() { -dx } else { dx };
        Point::new(
            self.pos.x.saturating_add(head_x).saturating_add(dx as i32),
            self.pos
                .y
                .saturating_add(self.head_offset.y)
                .saturating_add(dy as i32),
        )
    }

    /// 是否处于首次开箱或重播开箱流程。
    pub fn is_onboarding(&self) -> bool {
        self.onboard.is_some()
    }

    /// 当前开箱所在的幕。
    pub fn onboard_act(&self) -> Option<OnboardAct> {
        self.onboard.as_ref().map(OnboardState::act)
    }

    /// 当前开箱的道具渲染参数。
    pub fn onboard_visual(&self) -> Option<OnboardVisual> {
        self.onboard.as_ref().map(OnboardState::visual)
    }

    /// 当前开箱交互窗同步快照。
    pub fn onboard_ui(&self) -> Option<OnboardUiSnapshot> {
        self.onboard.as_ref().map(OnboardState::ui_snapshot)
    }

    /// 存档要带走的几样：数值、性格、年龄、品种、位置、窝、心思的进度。
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            pos: self.pos,
            nest: self.behavior.nest,
            needs: self.stats.needs(),
            personality: self.personality,
            age_months: self.age_months,
            breed: self.breed,
            sex: self.sex,
            metabolic_state: self.metabolic_state,
            taste_profile: self.taste_profile.clone(),
            trust: self.trust.value(),
            peak_trust: self.trust.peak(),
            play_habits: self.play_habits,
            owner_peak_hour_offset: self.circadian.offset_hours(),
            marks: self.mind.marks(),
        }
    }

    /// 载入存档。越界的值由各自的模块收进范围。
    pub fn restore(&mut self, snapshot: Snapshot) {
        self.stats.restore_needs(snapshot.needs);
        self.personality = snapshot.personality.sanitized();
        self.age_months = crate::stats::sanitize_age(snapshot.age_months);
        self.breed = snapshot.breed;
        self.sex = snapshot.sex;
        self.metabolic_state = snapshot.metabolic_state;
        let mut taste = snapshot.taste_profile;
        taste.sanitize();
        self.taste_profile = taste;
        self.trust =
            crate::stats::bonding::TrustState::from_persisted(snapshot.trust, snapshot.peak_trust);
        self.play_habits = snapshot.play_habits.sanitized();
        self.circadian =
            crate::stats::circadian::CircadianTracker::from_offset(snapshot.owner_peak_hour_offset);
        // 窝也要留在活动范围里，并对齐所在屏的地面线（兼容旧版 R9b 窝底留白 24px 存档）。
        let mut nest = self.clamped(snapshot.nest);
        let nest_idx = pick_area_idx(
            &self.areas,
            Rect::new(nest.x, nest.y, self.size.x, self.size.y),
        );
        let nest_area = self.areas.get(nest_idx).copied().unwrap_or(self.work);
        nest.y = floor_y(
            &nest_area,
            &Rect::new(nest.x, nest.y, self.size.x, self.size.y),
        );
        self.behavior.nest = nest;
        self.pos = self.clamped(snapshot.pos);
        self.behavior
            .cancel_physical(self.last_mono.unwrap_or_default());
        self.reset_motion();
        self.calibrate_support_after_restore();
        self.mind.restore(snapshot.marks.0, snapshot.marks.1);
    }

    /// 数值现状。
    pub fn needs(&self) -> crate::stats::Needs {
        self.stats.needs()
    }

    /// 性格维度。
    pub fn personality(&self) -> crate::stats::Personality {
        self.personality
    }

    /// 当前年龄（月）。
    pub fn age_months(&self) -> f32 {
        self.age_months
    }

    /// 猫咪品种。
    pub fn breed(&self) -> crate::stats::Breed {
        self.breed
    }

    /// 猫咪性别。
    pub fn sex(&self) -> crate::stats::Sex {
        self.sex
    }

    /// 猫咪代谢稳态。
    pub fn metabolic_state(&self) -> crate::stats::MetabolicState {
        self.metabolic_state
    }

    /// 先天口味偏置映射。
    pub fn taste_profile(&self) -> &crate::stats::TasteProfile {
        &self.taste_profile
    }

    /// 当前三元非对称瞬时情绪。
    pub fn affect(&self) -> crate::affect::Affect {
        self.affect
    }

    /// 向瞬时情绪注入一次脉冲。
    pub fn apply_affect_impulse(&mut self, channel: crate::affect::AffectChannel, delta: f32) {
        self.affect.apply_impulse(channel, delta);
    }

    /// 对话与互动引起的缓慢有界性格微漂移：单次幅度轻（<= 0.45），且严格钳制在 `[5.0, 98.0]` 内。
    pub fn nudge_personality_from_chat(
        &mut self,
        channel: crate::affect::AffectChannel,
        intensity: f32,
    ) {
        if !intensity.is_finite() || intensity <= 0.0 {
            return;
        }
        let t = intensity.clamp(0.0, 1.0);
        let (da, dc) = match channel {
            crate::affect::AffectChannel::Joy => (0.45 * t, 0.25 * t),
            crate::affect::AffectChannel::Fear => (-0.15 * t, -0.30 * t),
            crate::affect::AffectChannel::Anger => (-0.35 * t, -0.10 * t),
        };
        let p = self.personality.sanitized();
        self.personality = crate::stats::Personality {
            temperament: p.temperament,
            affectionate: (p.affectionate + da).clamp(5.0, 98.0),
            curious: (p.curious + dc).clamp(5.0, 98.0),
            boldness: p.boldness,
        };
    }

    /// 实时有效活泼度（`3.0..=100.0`，走 L4 `CapabilityView` 三段体脂曲线与微天气联动）。
    pub fn effective_lively(&self) -> f32 {
        self.capability_view().effective_lively
    }

    /// 实时有效慵懒度（`100 - effective_lively`）。
    pub fn effective_lazy(&self) -> f32 {
        self.capability_view().effective_lazy
    }

    /// 当前动态性格标签。
    pub fn personality_label(&self) -> &'static str {
        self.personality.label(&self.stats.needs(), self.age_months)
    }

    /// 情绪值，-1 到 1。负的蔫，正的欢（优先返回调试临时覆写）。
    pub fn mood(&self) -> f32 {
        self.debug.mood.unwrap_or_else(|| self.stats.mood())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::affect::AffectChannel;

    #[test]
    fn nudge_personality_from_chat_drifts_gently_and_stays_bounded() {
        let mut world = World::new(
            Point::new(0, 752),
            Point::new(192, 288),
            Rect::new(0, 0, 1920, 1040),
            1,
        );
        let base = world.personality();

        world.nudge_personality_from_chat(AffectChannel::Joy, 0.0);
        world.nudge_personality_from_chat(AffectChannel::Joy, -0.5);
        world.nudge_personality_from_chat(AffectChannel::Joy, f32::NAN);
        assert_eq!(world.personality(), base);

        world.nudge_personality_from_chat(AffectChannel::Joy, 0.5);
        let after_joy = world.personality();
        assert!(after_joy.affectionate > base.affectionate);
        assert!(after_joy.curious > base.curious);
        assert!(after_joy.affectionate - base.affectionate <= 0.30);

        for _ in 0..400 {
            world.nudge_personality_from_chat(AffectChannel::Joy, 1.0);
        }
        assert!((world.personality().affectionate - 98.0).abs() < 1e-4);
        assert!((world.personality().curious - 98.0).abs() < 1e-4);

        for _ in 0..800 {
            world.nudge_personality_from_chat(AffectChannel::Anger, 1.0);
            world.nudge_personality_from_chat(AffectChannel::Fear, 1.0);
        }
        assert!((world.personality().affectionate - 5.0).abs() < 1e-4);
        assert!((world.personality().curious - 5.0).abs() < 1e-4);
    }
}
