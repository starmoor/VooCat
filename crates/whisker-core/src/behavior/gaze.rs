//! 行为层向注视状态机输出的视线覆盖、被挡抬头与动作视线提示。

use super::*;

/// 停在不可跳障碍窗边缘时抬头看窗顶的时长（毫秒）。
pub(super) const BLOCKED_GLANCE_MS: u64 = 700;

impl BehaviorState {
    /// 当前动作交给注视状态机的统一视线覆盖（与 `apply_groom` 共用 `hind_antenna` 淡入淡出权重）。
    pub fn gaze_override(&self, now: MonoMs) -> GazeOverride {
        if self.current == Behavior::Sleep {
            return GazeOverride::Suppress;
        }
        // 起跳助跑、蓄力、飞行与落地前半程优先盯住跳跃目的地，不被微动作或光标打断。
        if let ActionPayload::Jump(j) = self.runner.active.payload {
            let look_target = match j.phase {
                JumpPhase::Anticipation | JumpPhase::Flight => true,
                JumpPhase::Landing => j.phase_ms.saturating_mul(2) < j.phase_dur_ms,
            };
            if look_target {
                return GazeOverride::Point(j.plan.land_foot);
            }
        }
        if self.runner.active.is_jump_approach()
            && let Some(next) = self.runner.plan.peek()
            && let ActionPayload::Jump(j) = next.payload
        {
            return GazeOverride::Point(j.plan.land_foot);
        }
        if let Some(ov) = self.dizzy.gaze_override() {
            return ov;
        }
        let (hind_antenna, groom_w) = if matches!(
            self.runner.active.payload,
            ActionPayload::Groom {
                style: GroomStyle::HindLeg
            }
        ) {
            let t = self.runner.active.elapsed_ms(now) as f32 / 1000.0;
            let total_s = self.groom_total_s();
            (
                poses::groom_hind_antenna(t, total_s),
                poses::groom_fade_weight(t, total_s),
            )
        } else {
            (0.0, 0.0)
        };
        if let Some(ov) = self.micros.gaze_override(self.facing_left, hind_antenna) {
            return ov;
        }
        if let Some((pt, until)) = self.blocked_glance
            && now <= until
        {
            return GazeOverride::Point(pt);
        }
        if matches!(
            self.current,
            Behavior::Greet | Behavior::ChasePeer | Behavior::Nuzzle
        ) && let Some((_, head)) = self.runner.active.peer()
        {
            return GazeOverride::Point(head);
        }
        if groom_w > 0.2 {
            return GazeOverride::Fixed(-0.92, 0.92);
        }
        if matches!(
            self.runner.active.payload,
            ActionPayload::Groom {
                style: GroomStyle::FacePaw
            }
        ) {
            return GazeOverride::Fixed(
                geom::local_to_pose_gaze_x(-0.62, self.facing_left, 0.0),
                0.82,
            );
        }
        self.current.base_gaze_override()
    }

    /// 设定短暂的被挡抬头注视点（过期后自动失效）。
    pub(super) fn set_blocked_glance(&mut self, point: Point, now: MonoMs) {
        self.blocked_glance = Some((point, MonoMs(now.0.saturating_add(BLOCKED_GLANCE_MS))));
    }

    /// 为动作配合眼神模式提供 `(默认屏幕视线方向, 是否允许近距光标吸引)` 提示。
    pub fn action_gaze_hint(&self) -> (Option<(f32, f32)>, bool) {
        let fwd = |lx: f32| geom::local_to_pose_gaze_x(lx, self.facing_left, 0.0);
        match self.current {
            Behavior::Walk => (Some((fwd(0.55), 0.06)), true),
            Behavior::Peek => (Some((fwd(0.65), -0.05)), true),
            Behavior::Stretch => (Some((fwd(0.35), -0.18)), false),
            Behavior::Yawn => (Some((0.0, -0.12)), false),
            Behavior::Drop => (Some((0.0, 0.72)), false),
            Behavior::Held => (Some((0.0, 0.25)), true),
            Behavior::Idle | Behavior::Watch => (None, true),
            Behavior::Jump
            | Behavior::Groom
            | Behavior::Knead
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
