//! 无状态预览采样入口：复用内核主动作与微动作姿态公式供 `voocat render` 出图与条带采样。

use super::super::*;

/// 无状态预览采样：直接复用内核主动作与微动作姿态公式，供 `voocat render` 出图与条带采样，避免手工复制公式漂移。
pub fn sample_preview_pose(
    behavior: Behavior,
    payload: ActionPayload,
    t_sec: f32,
    phase: f32,
    duration_ms: u64,
    micro: Option<(MicroId, u64)>,
) -> Pose {
    let mut state = BehaviorState::new(Point::new(0, 0), 1);
    state.current = behavior;
    state.runner.active = ActiveAction {
        behavior,
        started: Some(MonoMs(0)),
        deadline: (duration_ms > 0).then_some(MonoMs(duration_ms)),
        phase: if phase.is_finite() { phase } else { 0.0 },
        on_fail: StepFail::Abort,
        payload,
    };
    let t = if t_sec.is_finite() {
        t_sec.max(0.0)
    } else {
        0.0
    };
    let mut pose = Pose::default();
    state.apply_active_pose(t, &mut pose);
    if let Some((id, elapsed_ms)) = micro {
        micro_poses::apply_micro(
            ActiveMicro {
                id,
                elapsed_ms,
                variant: 0,
            },
            &mut pose,
        );
    }
    pose
}
