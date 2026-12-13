//! `BehaviorState` 对外状态查询、唤醒、外部请求、隐私静默与随机数辅助方法。

use super::{
    Action, ActiveAction, Behavior, BehaviorState, Context, FrameRateTier, HeadingOwner,
    IDLE_MIN_MS, MonoMs, SpeechCue, WanderFrequency,
};

impl BehaviorState {
    pub fn wander(&self) -> WanderFrequency {
        self.wander
    }

    /// 更改自主散步频率并重掷下一次散步等待时长。
    pub fn set_wander(&mut self, mode: WanderFrequency) {
        if self.wander != mode {
            self.wander = mode;
            self.wander_idle_ms = 0;
            self.wander_target_ms = self.roll_wander_target();
        }
    }

    pub(super) fn roll_wander_target(&mut self) -> u64 {
        let r = self.next_rand();
        self.wander.roll_delay(r)
    }

    /// 叫醒。睡着时坐起来发一会儿呆，别的行为不动。
    pub fn wake(&mut self, now: MonoMs, _ctx: &Context) {
        if self.current == Behavior::Sleep {
            self.runner.plan.clear();
            self.enter_idle(now);
        }
    }

    /// 外部请求让猫做一件短事（如伸懒腰）。遵守白名单与打断契约，暂不可切时写入单槽待办。
    pub fn perform(&mut self, behavior: Behavior, now: MonoMs, ctx: &Context) {
        self.submit_external(behavior, now, ctx);
    }

    /// 输密码捂眼时立刻停下当前活动并保持安静；睡觉、被拎起、下落、跳跃与扑跃腾空不被中断。
    pub fn stop_for_privacy(&mut self, now: MonoMs) {
        if self.suppresses_password_cover() {
            return;
        }
        self.record_peek_exit_if_needed();
        self.peek_roll = None;
        self.window_pass.take_if(|p| !p.inside);
        self.runner.clear_queue();
        self.clear_micros();
        self.runner.active = ActiveAction::idle(now, MonoMs(now.0.saturating_add(IDLE_MIN_MS)));
        #[cfg(test)]
        let prev = self.current;
        self.current = Behavior::Idle;
        #[cfg(test)]
        self.stats.record_behavior(prev, Behavior::Idle);
        self.wander_idle_ms = 0;
        self.interest = 0.0;
        self.near_cursor_ms = 0;
        self.active_ms = 0;
        self.bubble = None;
    }

    /// 立即清空活跃微动作、晕眩状态与挂起风味台词（如物理强制态下密码框刚聚焦时）。
    pub fn clear_micros(&mut self) {
        self.micros.clear();
        self.dizzy.clear();
        self.pending_flavor = None;
    }

    /// 记录一次照顾动作，供 `Groom` / 微动作 60 秒窗口调制。
    pub fn note_action(&mut self, action: Action, now: MonoMs) {
        match action {
            Action::Pet => self.last_pet_at = Some(now),
            Action::Eat | Action::Snack => self.last_eat_at = Some(now),
            _ => {}
        }
    }

    pub fn is_held(&self) -> bool {
        self.current == Behavior::Held
    }

    pub fn is_physical(&self) -> bool {
        self.current.is_physical()
    }

    pub fn suppresses_password_cover(&self) -> bool {
        self.current.suppresses_password_cover() || self.is_pounce_in_flight()
    }

    /// 当前是否正在回窝行走。
    pub fn is_walking_to_nest(&self) -> bool {
        self.runner.active.is_walking_to_nest()
    }

    pub(super) fn groom_total_s(&self) -> f32 {
        match (self.runner.active.started, self.runner.active.deadline) {
            (Some(s), Some(d)) if d > s => (d.0 - s.0) as f32 / 1000.0,
            _ => 5.0,
        }
    }

    /// 当前动作请求的帧率档位（有活跃微动作时临时升至 60fps）。
    pub fn frame_rate_tier(&self) -> FrameRateTier {
        if self.micros.has_active() || self.dizzy.is_active() {
            FrameRateTier::Full60
        } else {
            self.current.spec().frame_rate
        }
    }

    /// 这个行为要不要满帧。
    pub fn is_animated(&self) -> bool {
        self.frame_rate_tier() == FrameRateTier::Full60
    }

    /// 行为自带朝向，不跟光标翻身；仅 `AnimCursor` 归动画层。
    pub fn has_heading(&self) -> bool {
        self.dizzy.is_active() || self.current.spec().heading != HeadingOwner::AnimCursor
    }

    /// 是否正在理毛。
    pub fn is_grooming(&self) -> bool {
        self.current == Behavior::Groom
    }

    /// 仅单调推进单一步进水位；若 `mono <= last_step_at` 返回 `None`（避免同拍双倍步进）。
    pub fn advance_clock(&mut self, mono: MonoMs) -> Option<u64> {
        self.runner.advance_clock(mono)
    }

    /// 重置单调步进水位并清空微动作槽位（用于开箱起止）。
    pub fn reset_clock(&mut self) {
        self.runner.reset_clock();
        self.clear_micros();
    }

    /// 取出并清空暂存的 `Flavor` 台词提示（仅当仍归属当前动作时返回）。
    pub fn take_flavor_cue(&mut self) -> Option<SpeechCue> {
        self.pending_flavor
            .take()
            .and_then(|(owner, cue)| (owner == self.current).then_some(cue))
    }

    /// 取出并清空带来源动作的暂存 `Flavor` 项，供 `World::step_actions` 跨单拍步进校验。
    pub(crate) fn take_flavor_entry(&mut self) -> Option<(Behavior, SpeechCue)> {
        self.pending_flavor.take()
    }

    pub(super) fn next_rand(&mut self) -> u64 {
        crate::xorshift64(&mut self.rng)
    }

    /// 严格落在 `[0, 1)` 内的 53 位精度均匀随机浮点数。
    pub(super) fn next_unit_f64(&mut self) -> f64 {
        crate::next_unit_f64(&mut self.rng)
    }
}
