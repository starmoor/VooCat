//! 纯内核运行期互动里程碑计数与只读快照（ID-55 / ID-71）：汇总激光、纸箱、投喂、毛线球、呼噜、晒太阳、抓板、番茄钟、喝水打卡与今日便签全清累计次数，并处理便签全清庆贺联动。

use crate::affect::AffectChannel;

use super::*;

/// 今日便签全清庆贺文案。
pub const TODO_CLEAR_SPEAK_TEXT: &str = "今日待办全清啦，超棒！歇口气奖励自己一下~";
/// 今日便签全清庆贺气泡时长（毫秒）。
const TODO_CLEAR_SPEAK_MS: u64 = 5_000;

/// 供上层成就徽章与控制面读取的只读运行期互动里程碑快照。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MilestoneSnapshot {
    /// 激光红点扑击命中累计次数。
    pub laser_catches: u32,
    /// 钻纸箱躲猫猫探爪累计次数。
    pub peek_box_swats: u32,
    /// 小鱼干 / 猫条投喂累计次数。
    pub treats_fed: u32,
    /// 桌面毛线球伸爪拍击累计次数。
    pub yarn_bats: u32,
    /// 摸头呼噜节拍累计次数。
    pub purr_sessions: u32,
    /// 窗台晒太阳打盹累计次数。
    pub sunbath_sessions: u32,
    /// 猫抓板解压演出累计次数。
    pub scratch_sessions: u32,
    /// 番茄钟已完成专注轮次累计次数。
    pub pomodoro_completed: u32,
    /// 累计一起喝水打卡次数（ID-71）。
    pub drink_checkins: u64,
    /// 累计今日便签全清次数（ID-71）。
    pub todo_clears: u64,
}

/// `World` 内部持有的单调递增互动计数（跨会话不因单次道具重置或停止番茄钟而清零）。
#[derive(Debug, Clone, Default)]
pub(super) struct MilestoneCounters {
    laser_catches: u32,
    peek_box_swats: u32,
    yarn_bats: u32,
    pomodoro_completed: u32,
    drink_checkins: u64,
    todo_clears: u64,
}

impl MilestoneCounters {
    pub(super) const fn new() -> Self {
        Self {
            laser_catches: 0,
            peek_box_swats: 0,
            yarn_bats: 0,
            pomodoro_completed: 0,
            drink_checkins: 0,
            todo_clears: 0,
        }
    }

    pub(super) fn note_laser_catch(&mut self) {
        self.laser_catches = self.laser_catches.saturating_add(1);
    }

    pub(super) fn note_peek_box_swat(&mut self) {
        self.peek_box_swats = self.peek_box_swats.saturating_add(1);
    }

    pub(super) fn note_yarn_bat(&mut self) {
        self.yarn_bats = self.yarn_bats.saturating_add(1);
    }

    pub(super) fn note_pomodoro_completed(&mut self) {
        self.pomodoro_completed = self.pomodoro_completed.saturating_add(1);
    }

    pub(super) fn note_drink_checkin(&mut self) {
        self.drink_checkins = self.drink_checkins.saturating_add(1);
    }

    pub(super) fn note_todo_clear(&mut self) {
        self.todo_clears = self.todo_clears.saturating_add(1);
    }
}

impl World {
    /// 导出只读运行期互动里程碑计数快照，供上层成就系统直接读取。
    pub fn milestone_snapshot(&self) -> MilestoneSnapshot {
        MilestoneSnapshot {
            laser_catches: self.milestones.laser_catches,
            peek_box_swats: self.milestones.peek_box_swats,
            treats_fed: self.treat.status().fed_count,
            yarn_bats: self.milestones.yarn_bats,
            purr_sessions: self.petting_status().comfort_purr_count,
            sunbath_sessions: self.env_act.sunbath_sessions(),
            scratch_sessions: self.env_act.scratch_sessions(),
            pomodoro_completed: self.milestones.pomodoro_completed,
            drink_checkins: self.milestones.drink_checkins,
            todo_clears: self.milestones.todo_clears,
        }
    }

    /// 处理 `Event::TodoAllCleared`：受静默/隐私门控约束，庆贺今日便签全清（肉垫印 + 欢快弹跳 + 祝贺气泡）。
    pub(super) fn handle_todo_all_cleared(&mut self) -> Vec<Effect> {
        if self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.do_not_disturb
            || self.pomodoro.is_quiet_focus()
            || self.onboard.is_some()
            || self.depart.is_some()
        {
            return Vec::new();
        }
        let now = self.last_mono.unwrap_or(self.last_tick);
        self.milestones.note_todo_clear();
        self.affect.apply_impulse(AffectChannel::Joy, 0.25);
        self.rig_blender.apply_impulse(0.0, 130.0, 10.0);
        let mut effects = self.handle_pawprints_trigger();
        let text = TODO_CLEAR_SPEAK_TEXT.to_string();
        self.say_with_kind(
            text.clone(),
            crate::behavior::SpeechKind::Passive,
            now,
            TODO_CLEAR_SPEAK_MS,
        );
        if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.78, now) {
            effects.push(snd);
        }
        effects.push(Effect::Speak {
            text,
            ms: TODO_CLEAR_SPEAK_MS,
            reason: Reason::Petted {
                action: Action::Play,
            },
        });
        effects.push(Effect::Present);
        effects
    }
}
