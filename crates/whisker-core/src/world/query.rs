//! `World` 的公开只读查询、存档快照与恢复、数值情绪访问以及气泡发言接口。

use super::*;
use crate::time::LocalDay;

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
            marks: self.mind.marks(),
        }
    }

    /// 载入存档。越界的值由各自的模块收进范围。
    pub fn restore(&mut self, snapshot: Snapshot) {
        self.stats.restore_needs(snapshot.needs);
        self.personality = snapshot.personality.sanitized();
        self.age_months = crate::stats::sanitize_age(snapshot.age_months);
        self.breed = snapshot.breed;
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

    /// 当前三元非对称瞬时情绪。
    pub fn affect(&self) -> crate::affect::Affect {
        self.affect
    }

    /// 向瞬时情绪注入一次脉冲。
    pub fn apply_affect_impulse(&mut self, channel: crate::affect::AffectChannel, delta: f32) {
        self.affect.apply_impulse(channel, delta);
    }

    /// 实时有效活泼度（`3.0..=100.0`）。
    pub fn effective_lively(&self) -> f32 {
        self.personality
            .effective_lively(&self.stats.needs(), self.age_months)
    }

    /// 实时有效慵懒度（`100 - effective_lively`）。
    pub fn effective_lazy(&self) -> f32 {
        self.personality
            .effective_lazy(&self.stats.needs(), self.age_months)
    }

    /// 当前动态性格标签。
    pub fn personality_label(&self) -> &'static str {
        self.personality.label(&self.stats.needs(), self.age_months)
    }

    /// 情绪值，-1 到 1。负的蔫，正的欢（优先返回调试临时覆写）。
    pub fn mood(&self) -> f32 {
        self.debug.mood.unwrap_or_else(|| self.stats.mood())
    }

    /// 让猫说一句话，`ms` 毫秒后收起。睡着时先坐起来：闭着眼说话不像话。
    pub fn say(&mut self, text: impl Into<String>, now: MonoMs, ms: u64) {
        self.say_with_kind(text, crate::behavior::SpeechKind::Passive, now, ms);
    }

    /// 按指定交互档位让猫说一句话；`AckRequired` 常驻不自动收起，需点击确认或显式关闭。
    pub fn say_with_kind(
        &mut self,
        text: impl Into<String>,
        kind: crate::behavior::SpeechKind,
        now: MonoMs,
        ms: u64,
    ) {
        let text: String = text.into();
        let cut = fit_speech(&text);
        self.wake_behavior(now);
        self.behavior.say_with_kind(cut, kind, now, ms);
    }

    /// 说一条绑定提醒 ID 的常驻确认气泡。
    pub fn say_reminder(&mut self, id: impl Into<String>, text: impl Into<String>, now: MonoMs) {
        let text: String = text.into();
        let cut = fit_speech(&text);
        self.wake_behavior(now);
        self.behavior.say_reminder(id, cut, now);
    }

    /// 立即收起当前发言气泡。
    pub fn dismiss_bubble(&mut self) {
        self.behavior.dismiss_bubble();
    }

    /// 设置本实例是否触发手动定时提醒（多实例运行时仅中枢为 `true`）。
    pub fn set_reminders_enabled(&mut self, enabled: bool) {
        self.mind.set_reminders_enabled(enabled);
    }

    /// 标记指定提醒已被用户确认完成；单次提醒仅在此刻才标为 `done`。
    pub fn ack_reminder(&mut self, id: &str, now: UnixMs, day: LocalDay) {
        self.mind.ack_reminder(id, now, day);
    }

    /// 同步指定提醒的触发基线。
    pub fn mark_reminder_fired(&mut self, id: &str, now: UnixMs, day: LocalDay) {
        self.mind.mark_reminder_fired(id, now, day);
    }

    /// 同步指定提醒的稍后提醒截止时刻与待确认状态。
    pub fn snooze_reminder(&mut self, id: &str, snooze_until_ms: u64) {
        self.mind.snooze_reminder(id, snooze_until_ms);
    }

    /// 当前活跃气泡绑定的提醒 ID（非提醒气泡返回 `None`）。
    pub fn bubble_reminder_id(&self, now: MonoMs) -> Option<&str> {
        if self.depart.is_some() || self.onboard.is_some() {
            return None;
        }
        self.behavior
            .bubble
            .as_ref()
            .filter(|b| b.is_active(now))
            .and_then(|b| b.reminder_id.as_deref())
    }

    /// 此刻该显示的话及交互档位。
    pub fn speech_bubble(&self, now: MonoMs) -> Option<(&str, crate::behavior::SpeechKind)> {
        if self.depart.is_some() {
            return None;
        }
        if let Some(ob) = &self.onboard {
            return ob
                .speech()
                .map(|text| (text, crate::behavior::SpeechKind::Passive));
        }
        self.behavior
            .bubble
            .as_ref()
            .filter(|b| b.is_active(now))
            .map(|b| (b.text.as_str(), b.kind))
    }

    /// 此刻该显示的话。
    pub fn speech(&self, now: MonoMs) -> Option<&str> {
        self.speech_bubble(now).map(|(text, _)| text)
    }
}
