//! 免打扰模式中断与动作配合视线提示。

use crate::time::MonoMs;

use super::{
    Behavior, BehaviorState, geom,
    state::{ActionPayload, JumpPhase, JumpState},
};

impl BehaviorState {
    /// 开启免打扰时中止漫游、追逐、盯光标、打招呼、扑击与跳跃蓄力；保留睡觉、理毛、哈欠、伸懒腰、敲键盘、待机与拖拽/下落/飞行。
    pub fn enter_do_not_disturb(&mut self, now: MonoMs) {
        self.interest = 0.0;
        self.near_cursor_ms = 0;
        let cancel_active = matches!(
            self.current,
            Behavior::Walk
                | Behavior::ChaseCursor
                | Behavior::ChasePeer
                | Behavior::Watch
                | Behavior::Greet
                | Behavior::Pounce
        ) || matches!(
            self.runner.active.payload,
            ActionPayload::Jump(JumpState {
                phase: JumpPhase::Anticipation,
                ..
            })
        );
        if cancel_active {
            self.runner.plan.clear();
            self.runner.pending = None;
            self.enter_idle(now);
        } else {
            self.runner.plan.clear();
        }
    }

    /// 为动作配合眼神模式提供 `(默认屏幕视线方向, 是否允许近距光标吸引)` 提示。
    pub fn action_gaze_hint(&self) -> (Option<(f32, f32)>, bool) {
        let fwd = |lx: f32| geom::local_to_pose_gaze_x(lx, self.facing_left, 0.0);
        match self.current {
            Behavior::Walk => (Some((fwd(0.55), 0.06)), true),
            Behavior::Stretch => (Some((fwd(0.35), -0.18)), false),
            Behavior::Yawn => (Some((0.0, -0.12)), false),
            Behavior::Drop => (Some((0.0, 0.72)), false),
            Behavior::Held => (Some((0.0, 0.25)), true),
            Behavior::Idle | Behavior::Watch => (None, true),
            Behavior::Jump
            | Behavior::Groom
            | Behavior::Type
            | Behavior::Sleep
            | Behavior::ChaseCursor
            | Behavior::Pounce
            | Behavior::Greet
            | Behavior::ChasePeer
            | Behavior::Nuzzle => (None, false),
        }
    }
}
