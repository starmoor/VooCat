//! 氛围情绪粒子状态推导（只读）：将桌宠的睡眠、愉悦、踩奶、投喂余韵与昼夜静默陪伴映射为 4 种氛围粒子状态，并严格遵守全屏/隐私/勿扰/互动互斥门控。

use super::*;

/// 桌宠外围氛围情绪粒子种类（与渲染层 4 种氛围粒子原语一一对应）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmbientMoodKind {
    /// 睡眠 / 打盹时的缓慢漂浮 Zzz。
    SleepZzz,
    /// 高愉悦 / 踩奶 / 刚享用零食后的漂浮小爱心。
    HappyHearts,
    /// 深夜静默陪伴（22:00..05:00）的克制星月微光。
    NightMoon,
    /// 清晨（06:00..09:00）的柔和晨曦光斑。
    MorningGlow,
}

/// 氛围情绪粒子只读状态快照（供渲染层按连续相位无状态绘制）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmbientMoodState {
    pub kind: AmbientMoodKind,
    /// 粒子可见强度（`0.0..=1.0`）。
    pub intensity: f32,
    /// 连续动画相位（秒，有限非负）。
    pub phase_sec: f32,
}

/// 触发 `HappyHearts` 的瞬时 `Affect::joy` 阈值。
const HAPPY_JOY_THRESHOLD: f32 = 0.45;
/// 触发 `HappyHearts` 的综合情绪 `Stats::mood()` 阈值。
const HAPPY_MOOD_THRESHOLD: f32 = 0.55;

impl World {
    /// 推导当前帧的外围氛围情绪粒子状态（只读，不修改任何内部状态）。
    ///
    /// 严格静默门控：全屏、密码框聚焦、捂眼、勿扰、开箱、退场、激光逗猫或纸箱躲猫猫激活期间一律返回 `None`。
    pub fn ambient_mood_state(&self, now: MonoMs) -> Option<AmbientMoodState> {
        if self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.do_not_disturb
            || self.onboard.is_some()
            || self.depart.is_some()
            || self.laser_active()
            || self.peek_box_active()
            || self.yarn_active()
            || self.scratch_break_active()
        {
            return None;
        }

        let phase_sec = (now.0 as f64 / 1000.0) as f32;

        // 1. 睡眠/打盹优先显现缓慢漂浮的 Zzz。
        if self.behavior.current == Behavior::Sleep {
            return Some(AmbientMoodState {
                kind: AmbientMoodKind::SleepZzz,
                intensity: 0.85,
                phase_sec,
            });
        }

        // 2. 高愉悦、踩奶、或正在/刚完成零食投喂时显现漂浮小爱心。
        let afterglow = self.treat.afterglow_ratio(now);
        if self.treat.is_active() || afterglow > 0.0 {
            let intensity = if self.treat.is_active() {
                0.92
            } else {
                0.45 + 0.45 * afterglow
            };
            return Some(AmbientMoodState {
                kind: AmbientMoodKind::HappyHearts,
                intensity: intensity.clamp(0.0, 1.0),
                phase_sec,
            });
        }
        if self.behavior.current == Behavior::Knead {
            return Some(AmbientMoodState {
                kind: AmbientMoodKind::HappyHearts,
                intensity: 0.82,
                phase_sec,
            });
        }
        let affect = self.affect.sanitized();
        let mood = self.stats.mood();
        if affect.joy >= HAPPY_JOY_THRESHOLD || mood >= HAPPY_MOOD_THRESHOLD {
            let joy_score = if affect.joy >= HAPPY_JOY_THRESHOLD {
                0.50 + 0.45 * ((affect.joy - HAPPY_JOY_THRESHOLD) / (1.0 - HAPPY_JOY_THRESHOLD))
            } else {
                0.0
            };
            let mood_score = if mood >= HAPPY_MOOD_THRESHOLD {
                0.48 + 0.42 * ((mood - HAPPY_MOOD_THRESHOLD) / (1.0 - HAPPY_MOOD_THRESHOLD))
            } else {
                0.0
            };
            return Some(AmbientMoodState {
                kind: AmbientMoodKind::HappyHearts,
                intensity: joy_score.max(mood_score).clamp(0.0, 1.0),
                phase_sec,
            });
        }

        // 3. 深夜静默陪伴（22:00..05:00）显现克制星月微光；清晨（06:00..09:00）显现柔和晨曦光斑。
        if let Some(hour) = self.local_hour() {
            if !(5..22).contains(&hour) {
                return Some(AmbientMoodState {
                    kind: AmbientMoodKind::NightMoon,
                    intensity: 0.42,
                    phase_sec,
                });
            }
            if (6..9).contains(&hour) {
                return Some(AmbientMoodState {
                    kind: AmbientMoodKind::MorningGlow,
                    intensity: 0.50,
                    phase_sec,
                });
            }
        }

        None
    }
}
