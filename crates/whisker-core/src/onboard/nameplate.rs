//! 开箱第三幕鱼形铭牌子状态：草稿文本、聚焦状态、刻字/退格动画进度与 530ms 光标闪动相位。

use crate::sound::SoundCue;

use super::TagVisual;

/// 铭牌刻字动画时长，毫秒。
pub(super) const ENGRAVE_ANIM_MS: u64 = 250;
/// 铭牌退格擦除动画时长，毫秒。
pub(super) const ERASE_ANIM_MS: u64 = 160;
/// 铭牌输入框光标闪动半周期，毫秒（每 530ms 翻转一次亮灭）。
pub(super) const CARET_BLINK_MS: u64 = 530;

/// 第三幕铭牌输入与动画状态。
#[derive(Debug, Clone)]
pub(super) struct NameplateState {
    draft: String,
    focused: bool,
    engrave_ms: u64,
    erase_ms: u64,
    caret_ms: u64,
}

impl Default for NameplateState {
    fn default() -> Self {
        Self {
            draft: String::new(),
            focused: false,
            engrave_ms: ENGRAVE_ANIM_MS,
            erase_ms: ERASE_ANIM_MS,
            caret_ms: 0,
        }
    }
}

impl NameplateState {
    /// 进入第三幕时重置铭牌草稿与动画状态。
    pub fn reset(&mut self) {
        self.draft.clear();
        self.focused = false;
        self.engrave_ms = ENGRAVE_ANIM_MS;
        self.erase_ms = ERASE_ANIM_MS;
        self.caret_ms = 0;
    }

    pub fn draft(&self) -> &str {
        &self.draft
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// 聚焦铭牌：立刻亮起并重置光标相位，确保先常亮 530ms。
    pub fn focus(&mut self) {
        self.focused = true;
        self.caret_ms = 0;
    }

    /// 中文输入法拼音组合敲键：保持亮起与光标常亮，并返回轻刻字音效。
    pub fn compose_tick(&mut self) -> (SoundCue, f32) {
        self.focused = true;
        self.caret_ms = 0;
        (SoundCue::EngraveTick, 0.58)
    }

    /// 更新铭牌草稿（保留全部合法字符含标点），区分刻字与退格动画，并返回对应语义音效。
    pub fn set_text(&mut self, text: String, has_error: bool) -> Option<(SoundCue, f32)> {
        self.focused = true;
        self.caret_ms = 0;
        if has_error || text == self.draft {
            return None;
        }
        let prev_chars = self.draft.chars().count();
        let next_chars = text.chars().count();
        self.draft = text;
        if next_chars < prev_chars {
            self.erase_ms = 0;
            Some((SoundCue::EraseTick, 0.70))
        } else {
            self.engrave_ms = 0;
            Some((SoundCue::EngraveTick, 0.75))
        }
    }

    /// 确认名字：落字定型并重置刻字动画与光标相位。
    pub fn confirm(&mut self, clean: &str) {
        self.draft = clean.to_string();
        self.focused = true;
        self.engrave_ms = 0;
        self.erase_ms = ERASE_ANIM_MS;
        self.caret_ms = 0;
    }

    /// 推进刻字、退格与光标闪动计时。
    pub fn tick(&mut self, dt: u64, in_nameplate: bool) {
        self.engrave_ms = self.engrave_ms.saturating_add(dt).min(ENGRAVE_ANIM_MS);
        self.erase_ms = self.erase_ms.saturating_add(dt).min(ERASE_ANIM_MS);
        if in_nameplate && self.focused {
            self.caret_ms = self.caret_ms.saturating_add(dt);
        }
    }

    /// 猫耳随刻字/退格轻抽幅度（度）。
    pub fn ear_twitch(&self) -> f32 {
        if self.engrave_ms < ENGRAVE_ANIM_MS {
            let t = self.engrave_ms as f32 / ENGRAVE_ANIM_MS as f32;
            (t * std::f32::consts::PI).sin() * 8.0
        } else if self.erase_ms < ERASE_ANIM_MS {
            let t = self.erase_ms as f32 / ERASE_ANIM_MS as f32;
            -(t * std::f32::consts::PI).sin() * 5.0
        } else {
            0.0
        }
    }

    /// 生成渲染层 `TagVisual` 参数。
    pub fn visual(&self) -> TagVisual {
        let engrave = (self.engrave_ms as f32 / ENGRAVE_ANIM_MS as f32).clamp(0.0, 1.0);
        let erase = (self.erase_ms as f32 / ERASE_ANIM_MS as f32).clamp(0.0, 1.0);
        let tilt = if engrave < 1.0 {
            (engrave * std::f32::consts::PI * 2.0).sin() * 4.0
        } else if erase < 1.0 {
            -(erase * std::f32::consts::PI * 2.0).sin() * 3.5
        } else {
            0.0
        };
        let caret_on = self.focused && (self.caret_ms / CARET_BLINK_MS).is_multiple_of(2);
        TagVisual {
            name: if self.draft.is_empty() && !self.focused {
                "点铭牌开始刻".to_string()
            } else {
                self.draft.clone()
            },
            engrave,
            tilt,
            erase,
            dimmed: !self.focused,
            caret_on,
        }
    }
}
