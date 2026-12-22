//! 午间小憩与晚安仪式视觉快照派生接口（Batch 83 · ID-81）：基于既有 `wind_down` 状态只读推导 `wind_down_glow` 与 `night_lamp` 所需的归一化呼吸参数，并严守静默/隐私/退出门控。

use super::{WindDownKind, WindDownStatus, World};

/// 午间小憩/晚安仪式柔和光晕呼吸周期（毫秒）。
pub const WIND_DOWN_VISUAL_BREATH_MS: u64 = 5_200;

/// 与渲染层 `wind_down_glow` / `night_lamp` 对齐的视觉模式（零外部依赖）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindDownVisualMode {
    /// 午间小憩模式：柔和暖光，不点亮夜灯。
    Nap,
    /// 晚安仪式模式：柔光伴随温和呼吸夜灯。
    Goodnight,
}

/// 供渲染叠层直接消费的只读视觉快照（零外部依赖）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindDownVisualSnapshot {
    /// 当前视觉模式（`Nap` 或 `Goodnight`）。
    pub mode: WindDownVisualMode,
    /// 归一化呼吸相位（`0.0..=1.0`，严格有限）。
    pub phase: f32,
    /// 主柔光强度（`0.0..=1.0`，严格有限）。
    pub intensity: f32,
    /// 床头夜灯呼吸强度（`Nap` 恒为 `0.0`；`Goodnight` 位于 `(0.0, 1.0]` 且严格有限）。
    pub night_lamp_intensity: f32,
}

impl World {
    /// 是否命中禁止输出收尾仪式视觉快照的静默、隐私、拖拽或离场门控。
    fn wind_down_visual_blocked(&self) -> bool {
        self.do_not_disturb
            || self.perception.password_focus
            || self.cover.is_active()
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.behavior.is_held()
            || self.behavior.is_physical()
    }

    /// 仅在 `wind_down` 处于 `Resting` 且未命中静默/隐私/拖拽/离场门控时导出只读视觉快照。
    pub fn wind_down_visual_snapshot(&self) -> Option<WindDownVisualSnapshot> {
        if self.wind_down_visual_blocked() {
            return None;
        }
        let WindDownStatus::Resting { kind } = self.wind_down_status(self.last_tick) else {
            return None;
        };

        let period = WIND_DOWN_VISUAL_BREATH_MS.max(1);
        let phase = ((self.last_tick.0 % period) as f32 / period as f32).clamp(0.0, 1.0);
        let wave = (0.5 - 0.5 * (phase * std::f32::consts::TAU).cos()).clamp(0.0, 1.0);
        let intensity = (0.55 + 0.45 * wave).clamp(0.0, 1.0);

        let (mode, night_lamp_intensity) = match kind {
            WindDownKind::MiddayNap => (WindDownVisualMode::Nap, 0.0),
            WindDownKind::Goodnight => (
                WindDownVisualMode::Goodnight,
                (0.45 + 0.45 * wave).clamp(0.0, 1.0),
            ),
        };

        Some(WindDownVisualSnapshot {
            mode,
            phase,
            intensity,
            night_lamp_intensity,
        })
    }
}
