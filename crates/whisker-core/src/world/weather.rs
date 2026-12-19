//! 桌面微天气氛围窗景状态机与猫咪天气反应（ID-51）：纯本地手工切换，零联网，全屏/隐私/免打扰/开箱/离场静默门控。

use crate::{affect::AffectChannel, behavior::MicroId, event::WeatherKind};

use super::*;

/// 微天气切入后的柔和渐显时长（毫秒）。
pub const WEATHER_FADE_IN_MS: u64 = 1_500;
/// 猫咪对微天气产生克制陪伴反应的冷却间隔（毫秒）。
pub const WEATHER_REACTION_COOLDOWN_MS: u64 = 18_000;

/// 供下批渲染层与控制面直连的只读桌面微天气视觉快照。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherVisualState {
    /// 当前生效的微天气种类（不会是 `Clear`）。
    pub kind: WeatherKind,
    /// 当前氛围渲染强度（`0.0..=1.0`，切入后平滑渐显）。
    pub intensity: f32,
    /// 连续单调动画相位秒数，用于驱动雨丝、雪片、落叶与阳光光束微动。
    pub phase_secs: f32,
}

/// `World` 内部持有的微天气状态（仅驻留内存，不写入 `Snapshot`）。
#[derive(Debug, Clone)]
pub(super) struct WeatherState {
    kind: WeatherKind,
    started_at: MonoMs,
    intensity: f32,
    last_reaction_at: Option<MonoMs>,
    reaction_count: u32,
}

impl WeatherState {
    pub(super) fn new() -> Self {
        Self {
            kind: WeatherKind::Clear,
            started_at: MonoMs(0),
            intensity: 0.0,
            last_reaction_at: None,
            reaction_count: 0,
        }
    }

    pub(super) fn kind(&self) -> WeatherKind {
        self.kind
    }

    pub(super) fn is_fading_in(&self) -> bool {
        self.kind != WeatherKind::Clear && self.intensity < 0.99
    }

    pub(super) fn reaction_count(&self) -> u32 {
        self.reaction_count
    }
}

impl World {
    /// 当前手工设定的微天气种类（含被静默门控临时压制时的底层设定）。
    pub fn weather_kind(&self) -> WeatherKind {
        self.weather.kind()
    }

    /// 累计微天气触发的猫咪陪伴反应次数。
    pub fn weather_reaction_count(&self) -> u32 {
        self.weather.reaction_count()
    }

    /// 当前是否处于微天气静默门控（全屏、密码框、隐私捂眼、免打扰、开箱或离场）。
    pub fn weather_suppressed(&self) -> bool {
        self.perception.has_fullscreen()
            || self.perception.password_focus
            || self.cover.is_active()
            || self.do_not_disturb
            || self.onboard.is_some()
            || self.depart.is_some()
    }

    /// 导出只读微天气视觉状态快照；`Clear` 或命中静默门控时返回 `None`。
    pub fn weather_visual_state(&self, now: MonoMs) -> Option<WeatherVisualState> {
        if self.weather.kind == WeatherKind::Clear || self.weather_suppressed() {
            return None;
        }
        let elapsed_ms = now.0.saturating_sub(self.weather.started_at.0);
        let intensity = if self.weather.intensity > 0.0 {
            self.weather.intensity.clamp(0.0, 1.0)
        } else {
            (elapsed_ms as f32 / WEATHER_FADE_IN_MS as f32).clamp(0.15, 1.0)
        };
        let phase_secs = elapsed_ms as f32 / 1000.0;
        Some(WeatherVisualState {
            kind: self.weather.kind,
            intensity,
            phase_secs,
        })
    }

    /// 处理 `Event::Weather(WeatherKind)` 切换命令。
    pub(super) fn handle_weather_command(&mut self, kind: WeatherKind) -> Vec<Effect> {
        let now = self.last_mono.unwrap_or(self.last_tick);
        if self.weather.kind != kind {
            self.weather.kind = kind;
            self.weather.started_at = now;
            self.weather.intensity = if kind == WeatherKind::Clear {
                0.0
            } else {
                0.15
            };
            self.weather.last_reaction_at = None;
        }
        vec![Effect::Present]
    }

    /// 每拍推进微天气强度渐显与猫咪克制陪伴反应。
    pub(super) fn tick_weather(&mut self, now: MonoMs, dt_ms: u64) -> Vec<Effect> {
        if self.weather.kind == WeatherKind::Clear {
            self.weather.intensity = 0.0;
            return Vec::new();
        }
        let dt = (dt_ms as f32 / 1000.0).min(0.25);
        if self.weather_suppressed() {
            return Vec::new();
        }
        let fade_rate = 1000.0 / WEATHER_FADE_IN_MS as f32;
        self.weather.intensity = (self.weather.intensity + dt * fade_rate).clamp(0.0, 1.0);

        // 活跃道具互动、被拎起或非空闲态下不打断猫咪当前行为。
        if self.behavior.is_physical()
            || self.behavior.current != Behavior::Idle
            || self.laser_active()
            || self.peek_box_active()
            || self.treat_active()
            || self.yarn_active()
            || self.scratch_break_active()
        {
            return Vec::new();
        }
        let due = self
            .weather
            .last_reaction_at
            .is_none_or(|t| now.0.saturating_sub(t.0) >= WEATHER_REACTION_COOLDOWN_MS);
        if !due || now.0.saturating_sub(self.weather.started_at.0) < 1_200 {
            return Vec::new();
        }

        self.weather.last_reaction_at = Some(now);
        self.weather.reaction_count = self.weather.reaction_count.saturating_add(1);
        let mut effects = Vec::new();
        match self.weather.kind {
            WeatherKind::Clear => {}
            WeatherKind::Sunbeam => {
                // 暖阳晴光：微增暖意舒适感并偶发慢眨眼。
                self.affect.apply_impulse(AffectChannel::Joy, 0.10);
                let _ = self.behavior.force_micro(MicroId::SlowBlink, None);
            }
            WeatherKind::Rain => {
                // 细雨微增打盹与卷尾蜷缩倾向。
                self.affect.apply_impulse(AffectChannel::Joy, 0.05);
                let _ = self.behavior.force_micro(MicroId::TailWrap, None);
            }
            WeatherKind::Snow | WeatherKind::Leaves => {
                // 飘雪 / 落叶：偶发仰头好奇观望微动作与轻柔短鸣。
                self.affect.apply_impulse(AffectChannel::Joy, 0.08);
                let _ = self.behavior.force_micro(MicroId::HeadTilt, None);
                if let Some(snd) = self.try_emit_sound(SoundCue::Chirp, 0.45, now) {
                    effects.push(snd);
                }
            }
        }
        effects
    }
}
