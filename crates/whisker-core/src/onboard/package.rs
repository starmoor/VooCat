//! 第一幕快递包裹子状态：空降落地、等待点击定时轻晃（15 秒超时自掀盖）与 `FALL_G` 重力窜出。
//! 子模块导航：窜出物理积分 `dart`，包裹渲染参数计算 `visual`。

use crate::{
    geom::{Point, Rect},
    sound::SoundCue,
};

use super::{PackageVisual, farthest_corner};

mod dart;
mod visual;

/// 包裹下落与落地回弹时长，毫秒。
pub(super) const PKG_DROP_MS: u64 = 550;
pub(super) const PKG_LAND_MS: u64 = 850;
/// 落地等待点击时的周期轻晃间隔（1.8 秒）与单次双晃时长（0.52 秒）。
pub(super) const PKG_SHAKE_PERIOD_MS: u64 = 1_800;
const PKG_SHAKE_BURST_MS: u64 = 520;
/// 切换便签时的单次轻晃反馈时长，毫秒（不重置 15 秒自掀盖计时）。
pub(super) const PKG_NOTE_WIGGLE_MS: u64 = 280;
/// 落地后无人点击满 15 秒，猫从盒内顶开盖子自行窜出。
pub(super) const PKG_AUTO_OPEN_MS: u64 = 15_000;
/// 点击弹盖与猫自行顶盖的开盖时长，毫秒。
const PKG_CLICK_OPEN_MS: u64 = 380;
const PKG_SELF_OPEN_MS: u64 = 560;
/// 窜出落地缓冲时长，毫秒。
const DART_LANDING_MS: u64 = 180;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct DartState {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub floor_y: i32,
    pub target_x: i32,
    pub landing_ms: Option<u64>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum PackagePhase {
    Dropping { elapsed_ms: u64 },
    WaitingClick { wait_ms: u64 },
    Opening { elapsed_ms: u64, self_opened: bool },
    Darting(DartState),
}

impl Default for PackagePhase {
    fn default() -> Self {
        Self::Dropping { elapsed_ms: 0 }
    }
}

/// 推进第一幕单拍后的输出。
pub(super) struct PackageTick {
    pub pos: Option<Point>,
    pub facing_left: Option<bool>,
    pub enter_flee: bool,
    pub sound: Option<(SoundCue, f32)>,
}

/// 第一幕包裹与窜出状态机。
#[derive(Debug, Clone, Default)]
pub(super) struct PackageState {
    phase: PackagePhase,
    /// 便签切换触发的短轻晃已走毫秒数；独立于 `phase` 计时，不影响 15 秒自掀盖。
    note_wiggle_ms: Option<u64>,
}

impl PackageState {
    pub fn reset(&mut self) {
        self.phase = PackagePhase::Dropping { elapsed_ms: 0 };
        self.note_wiggle_ms = None;
    }

    pub fn phase(&self) -> PackagePhase {
        self.phase
    }

    /// 是否处于允许编辑或切换寄出便签的阶段（仅下落与等待点击）。
    pub fn can_edit_note(&self) -> bool {
        matches!(
            self.phase,
            PackagePhase::Dropping { .. } | PackagePhase::WaitingClick { .. }
        )
    }

    /// 便签切换时触发一次轻晃反馈，不改动下落或 15 秒等待点击计时。
    pub fn trigger_note_wiggle(&mut self) {
        if self.can_edit_note() {
            self.note_wiggle_ms = Some(0);
        }
    }

    fn note_wiggle_offset(&self) -> (f32, f32, f32) {
        let Some(ms) = self.note_wiggle_ms else {
            return (0.0, 0.0, 0.0);
        };
        let u = (ms as f32 / PKG_NOTE_WIGGLE_MS as f32).clamp(0.0, 1.0);
        let env = (u * std::f32::consts::PI).sin();
        let wave = (u * 2.0 * std::f32::consts::PI).sin();
        (0.03 * wave.abs() * env, wave * 5.5 * env, 0.10 * env)
    }

    /// 落地等待期间被用户点击：立刻弹开盒盖准备窜出。
    pub fn on_click(&mut self) -> bool {
        if matches!(self.phase, PackagePhase::WaitingClick { .. }) {
            self.phase = PackagePhase::Opening {
                elapsed_ms: 0,
                self_opened: false,
            };
            self.note_wiggle_ms = None;
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    pub fn is_waiting_click(&self) -> bool {
        matches!(self.phase, PackagePhase::WaitingClick { .. })
    }

    #[cfg(test)]
    pub fn is_self_opened(&self) -> bool {
        matches!(
            self.phase,
            PackagePhase::Opening {
                self_opened: true,
                ..
            }
        )
    }

    #[cfg(test)]
    pub fn is_darting(&self) -> bool {
        matches!(self.phase, PackagePhase::Darting(_))
    }

    pub fn tick(
        &mut self,
        dt: u64,
        box_pos: Point,
        cursor: Option<Point>,
        area: Rect,
        size: Point,
        scale: f32,
    ) -> PackageTick {
        let mut out = PackageTick {
            pos: None,
            facing_left: None,
            enter_flee: false,
            sound: None,
        };
        let s = if scale.is_finite() {
            scale.max(0.5)
        } else {
            1.0
        };
        let floor_y = area.bottom().saturating_sub(size.y).max(area.y);

        match &mut self.phase {
            PackagePhase::Dropping { elapsed_ms } => {
                let prev = *elapsed_ms;
                *elapsed_ms = elapsed_ms.saturating_add(dt);
                if prev < PKG_DROP_MS && *elapsed_ms >= PKG_DROP_MS {
                    out.sound = Some((SoundCue::Land, 0.72));
                }
                if *elapsed_ms >= PKG_LAND_MS {
                    let overflow = *elapsed_ms - PKG_LAND_MS;
                    self.phase = PackagePhase::WaitingClick { wait_ms: overflow };
                }
            }
            PackagePhase::WaitingClick { wait_ms } => {
                let prev = *wait_ms;
                let prev_bucket = prev / PKG_SHAKE_PERIOD_MS;
                *wait_ms = wait_ms.saturating_add(dt);
                if *wait_ms >= PKG_AUTO_OPEN_MS {
                    self.phase = PackagePhase::Opening {
                        elapsed_ms: 0,
                        self_opened: true,
                    };
                    self.note_wiggle_ms = None;
                    out.sound = Some((SoundCue::BoxRustle, 0.85));
                } else if prev == 0 || (*wait_ms / PKG_SHAKE_PERIOD_MS) > prev_bucket {
                    out.sound = Some((SoundCue::BoxRustle, 0.62));
                }
            }
            PackagePhase::Opening {
                elapsed_ms,
                self_opened,
            } => {
                *elapsed_ms = elapsed_ms.saturating_add(dt);
                let dur = if *self_opened {
                    PKG_SELF_OPEN_MS
                } else {
                    PKG_CLICK_OPEN_MS
                };
                if *elapsed_ms >= dur {
                    self.phase = PackagePhase::Darting(dart::launch_dart(
                        box_pos, floor_y, cursor, area, size, s, &mut out,
                    ));
                }
            }
            PackagePhase::Darting(dart) => {
                dart::step_dart(dart, dt, area, size, s, &mut out);
                if dart.landing_ms.is_some() {
                    return out;
                }
            }
        }
        if let Some(ms) = self.note_wiggle_ms.as_mut() {
            *ms = ms.saturating_add(dt);
            if *ms >= PKG_NOTE_WIGGLE_MS {
                self.note_wiggle_ms = None;
            }
        }
        out
    }

    /// 窜出阶段（开盖弹起、低平弧线冲刺与落地缓冲）进度快照，供 `onboard/pose.rs` 合成姿态。
    pub fn open_progress(&self) -> f32 {
        match self.phase {
            PackagePhase::Opening {
                elapsed_ms,
                self_opened,
            } => {
                let dur = if self_opened {
                    PKG_SELF_OPEN_MS
                } else {
                    PKG_CLICK_OPEN_MS
                };
                (elapsed_ms as f32 / dur as f32).clamp(0.0, 1.0)
            }
            PackagePhase::Darting(_) => 1.0,
            _ => 0.0,
        }
    }

    pub fn dart_landing_progress(&self) -> Option<f32> {
        match self.phase {
            PackagePhase::Darting(d) => d
                .landing_ms
                .map(|ms| (ms as f32 / DART_LANDING_MS as f32).clamp(0.0, 1.0)),
            _ => None,
        }
    }
}
