//! 27 个内置过程微动作的姿态叠加入口与公共插值工具（所有旋转角单位均为度）。
//! 子模块导航：基础轻细节组见 `micro_poses/detail.rs`，ID-39 轻细节组见 `micro_poses/id39.rs`、`micro_poses/id39_extra.rs` 与 `micro_poses/id39_more.rs`，显著插曲组见 `micro_poses/expressive.rs`。

use crate::pose::Pose;

use super::micro::{ActiveMicro, MicroId};

mod detail;
mod expressive;
mod id39;
mod id39_extra;
mod id39_more;

pub(super) fn lerp(a: f32, b: f32, w: f32) -> f32 {
    a + (b - a) * w
}

pub(super) fn fin(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

pub(super) fn smoothstep01(w: f32) -> f32 {
    let s = w.clamp(0.0, 1.0);
    s * s * (3.0 - 2.0 * s)
}

pub(super) fn hold_progress(active: ActiveMicro) -> Option<f32> {
    let env = active.id.spec().envelope;
    let a = env.attack_ms as f32;
    let h = (env.hold_ms as f32).max(1.0);
    let ms = active.elapsed_ms as f32;
    (ms >= a && ms < a + h).then(|| ((ms - a) / h).clamp(0.0, 1.0))
}

/// 27 个内置微动作的姿态曲线（所有旋转角单位为度）。
pub(super) fn apply_micro(active: ActiveMicro, pose: &mut Pose) {
    let w = active.weight();
    if w <= 0.0 || !w.is_finite() {
        return;
    }
    let total = active.id.spec().envelope.total_ms().max(1) as f32;
    let u = (active.elapsed_ms as f32 / total).clamp(0.0, 1.0);
    let t = active.elapsed_ms as f32 / 1000.0;

    match active.id {
        MicroId::ScruffStruggle
        | MicroId::HeldCurl
        | MicroId::Sneeze
        | MicroId::Stumble
        | MicroId::TailGlance
        | MicroId::DreamKick
        | MicroId::KeyboardMash
        | MicroId::GroomPause => expressive::apply(active, w, u, t, pose),
        MicroId::EarTwitch
        | MicroId::LedgeDangle
        | MicroId::HeadTilt
        | MicroId::SlowBlink
        | MicroId::PawShake
        | MicroId::EarFlatten => detail::apply(active, w, u, pose),
        MicroId::TailWrap | MicroId::NoseLick | MicroId::BackRipple | MicroId::LoafTuck => {
            id39::apply(active, w, pose)
        }
        MicroId::WhiskerSplay | MicroId::ChirpChatter | MicroId::CheekRub => {
            id39_extra::apply(active, w, pose)
        }
        MicroId::TailTipFlick
        | MicroId::EarSwivel
        | MicroId::PawTuckShift
        | MicroId::ChinStretch
        | MicroId::NoseTwitch
        | MicroId::ShoulderRoll => id39_more::apply(active, w, pose),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groom_pause_relaxes_hind_antenna_without_crossing_gaze_threshold() {
        let pause = ActiveMicro {
            id: MicroId::GroomPause,
            elapsed_ms: 350,
            variant: 0,
        };
        let mut hind = Pose {
            hind_antenna: 0.95,
            ..Pose::default()
        };
        apply_micro(pause, &mut hind);
        assert!(hind.hind_antenna < 0.80 && hind.hind_antenna > 0.50);
        let mut low = Pose {
            hind_antenna: 0.22,
            ..Pose::default()
        };
        apply_micro(pause, &mut low);
        assert!(low.hind_antenna >= 0.20 && low.hind_antenna <= 0.22);
        let mut face = Pose {
            hind_antenna: 0.0,
            ..Pose::default()
        };
        apply_micro(pause, &mut face);
        assert_eq!(face.hind_antenna, 0.0);
    }
}
