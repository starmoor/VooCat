//! 晕眩包络与姿态曲线：管理淡入淡出强度、相位推进、姿态叠加及无状态预览采样。

use crate::pose::{BodyMode, Pose};

use super::super::geom::smoothstep;
use super::DIZZY_DEFAULT_MS;

/// 晕眩最短有效时长（毫秒），避免外部触发传入 0 导致无意义闪烁。
pub(super) const DIZZY_MIN_MS: u64 = 240;
/// 晕眩强度的淡入与淡出时长（毫秒）。
const DIZZY_ATTACK_MS: u64 = 180;
const DIZZY_RELEASE_MS: u64 = 560;
/// 晕眩相位角速度（弧度/秒）。
const DIZZY_PHASE_SPEED: f32 = 5.2;

#[derive(Debug, Clone, Copy)]
pub(super) struct ActiveDizzy {
    pub(super) elapsed_ms: u64,
    pub(super) duration_ms: u64,
    pub(super) dir: f32,
}

impl ActiveDizzy {
    pub(super) fn intensity(self) -> f32 {
        if self.elapsed_ms >= self.duration_ms || self.duration_ms == 0 {
            return 0.0;
        }
        let half = (self.duration_ms / 2).max(1);
        let attack = DIZZY_ATTACK_MS.min(half) as f32;
        let release = DIZZY_RELEASE_MS.min(half) as f32;
        let in_w = smoothstep(self.elapsed_ms as f32 / attack);
        let rem = self.duration_ms.saturating_sub(self.elapsed_ms) as f32;
        let out_w = smoothstep(rem / release);
        in_w.min(out_w)
    }

    pub(super) fn phase(self) -> f32 {
        (self.elapsed_ms as f32 / 1000.0) * DIZZY_PHASE_SPEED * self.dir
    }
}

pub(super) fn apply_dizzy_curve(pose: &mut Pose, w: f32, phase: f32, grounded: bool) {
    if w <= 0.001 {
        return;
    }
    let sway = phase * 0.72;
    let s = sway.sin();
    let c = sway.cos();
    pose.head_tilt += s * 8.5 * w;
    pose.head_dx += c * 2.1 * w;
    // 略微低头、双耳向外垂成“飞机耳”并带轻微惯性滞后：贴合真实猫咪晃神感，也确保坐姿下在 192×192 内不触顶裁切。
    pose.head_dy += (3.8 + (sway * 2.0).sin() * 0.9) * w;
    pose.ear_l += (-19.0 + c * 3.0) * w;
    pose.ear_r += (19.0 + c * 3.0) * w;
    if grounded {
        pose.body_tilt += (sway - 0.5).sin() * 2.4 * w;
        pose.body_squash += (0.96 - pose.body_squash) * (0.5 * w);
    }
    let target_open = 1.0 - 0.20 * w;
    pose.eye_open = pose.eye_open.min(target_open);
    pose.blush = pose.blush.max(0.68 * w);
    pose.dizzy = w;
    pose.dizzy_phase = phase;
}

/// 供 `voocat render --pose dizzy` 使用的无状态晕眩姿态采样（直接复用内核曲线）。
pub fn sample_preview_dizzy(t_sec: f32) -> Pose {
    let t = if t_sec.is_finite() {
        t_sec.max(0.0)
    } else {
        0.0
    };
    let active = ActiveDizzy {
        elapsed_ms: (t * 1000.0).round() as u64,
        duration_ms: DIZZY_DEFAULT_MS,
        dir: 1.0,
    };
    let mut pose = Pose {
        mode: BodyMode::Sit,
        ..Pose::default()
    };
    apply_dizzy_curve(&mut pose, active.intensity(), active.phase(), true);
    pose.sanitized()
}
