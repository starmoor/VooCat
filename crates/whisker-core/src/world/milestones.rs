//! 纯内核运行期互动里程碑计数与只读快照（ID-55）：汇总激光、纸箱、投喂、毛线球、呼噜、晒太阳、抓板与番茄钟累计次数。

use super::*;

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
}

/// `World` 内部持有的单调递增互动计数（跨会话不因单次道具重置或停止番茄钟而清零）。
#[derive(Debug, Clone, Default)]
pub(super) struct MilestoneCounters {
    laser_catches: u32,
    peek_box_swats: u32,
    yarn_bats: u32,
    pomodoro_completed: u32,
}

impl MilestoneCounters {
    pub(super) const fn new() -> Self {
        Self {
            laser_catches: 0,
            peek_box_swats: 0,
            yarn_bats: 0,
            pomodoro_completed: 0,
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
        }
    }
}
