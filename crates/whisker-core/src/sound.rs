//! 声音系统内核契约与防吵闹门控：纯语义音效提示枚举 `SoundCue` 与零依赖确定性 `SoundGate`。
//! 音频合成与平台播放分别位于 `whisker-platform` 与各平台后端，内核仅按单调时钟决定何时发射 `Effect::PlaySound`。

use crate::{effect::Effect, time::MonoMs};

/// 内置语义音效种类总数，与 `SoundCue::index()` 一一对应。
pub const SOUND_CUE_COUNT: usize = 15;

/// 全局普通音效最小触发间隔（毫秒），防止短时间内多音效叠加吵闹。
pub const GLOBAL_MIN_GAP_MS: u64 = 60;
/// 敲击/刻字/退格类高频轻音的全局最小触发间隔（毫秒）。
pub const FAST_GLOBAL_MIN_GAP_MS: u64 = 45;

/// 桌宠可触发的语义音效类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoundCue {
    /// 轻喵（聊天回复、主动打招呼、互动回应）。
    Meow,
    /// 温暖呼噜（抚摸、踩奶、安抚）。
    Purr,
    /// 短促啾/咪（发现光标、惊喜、歪头注目）。
    Chirp,
    /// 轻跃起跳。
    Jump,
    /// 落地轻墩。
    Land,
    /// 扑跃或开箱窜出呼啸。
    Pounce,
    /// 小喷嚏。
    Sneeze,
    /// 哈欠轻哼。
    Yawn,
    /// 敲键盘轻哒。
    KeyTap,
    /// 纸箱晃动或掀盖沙沙声。
    BoxRustle,
    /// 铭牌刻字清脆落刀叮声。
    EngraveTick,
    /// 铭牌退格轻刮金属屑声。
    EraseTick,
    /// 定时提醒或呼叫喵星成功轻铃。
    Chime,
    /// 投喂小鱼干或猫条时的轻脆咀嚼/吧唧声。
    Munch,
    /// 吃猫条等超爱零食时的急切「喵嗷喵嗷」撒娇叫声。
    TreatMeow,
}

impl SoundCue {
    /// 全部内置音效类型，供合成器预热、单测与回归遍历使用。
    pub const ALL: [SoundCue; SOUND_CUE_COUNT] = [
        SoundCue::Meow,
        SoundCue::Purr,
        SoundCue::Chirp,
        SoundCue::Jump,
        SoundCue::Land,
        SoundCue::Pounce,
        SoundCue::Sneeze,
        SoundCue::Yawn,
        SoundCue::KeyTap,
        SoundCue::BoxRustle,
        SoundCue::EngraveTick,
        SoundCue::EraseTick,
        SoundCue::Chime,
        SoundCue::Munch,
        SoundCue::TreatMeow,
    ];

    /// 紧凑数组下标（`0..SOUND_CUE_COUNT`）。
    pub const fn index(self) -> usize {
        match self {
            SoundCue::Meow => 0,
            SoundCue::Purr => 1,
            SoundCue::Chirp => 2,
            SoundCue::Jump => 3,
            SoundCue::Land => 4,
            SoundCue::Pounce => 5,
            SoundCue::Sneeze => 6,
            SoundCue::Yawn => 7,
            SoundCue::KeyTap => 8,
            SoundCue::BoxRustle => 9,
            SoundCue::EngraveTick => 10,
            SoundCue::EraseTick => 11,
            SoundCue::Chime => 12,
            SoundCue::Munch => 13,
            SoundCue::TreatMeow => 14,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            SoundCue::Meow => "meow",
            SoundCue::Purr => "purr",
            SoundCue::Chirp => "chirp",
            SoundCue::Jump => "jump",
            SoundCue::Land => "land",
            SoundCue::Pounce => "pounce",
            SoundCue::Sneeze => "sneeze",
            SoundCue::Yawn => "yawn",
            SoundCue::KeyTap => "key_tap",
            SoundCue::BoxRustle => "box_rustle",
            SoundCue::EngraveTick => "engrave_tick",
            SoundCue::EraseTick => "erase_tick",
            SoundCue::Chime => "chime",
            SoundCue::Munch => "munch",
            SoundCue::TreatMeow => "treat_meow",
        }
    }

    /// 单类音效的最小冷却间隔（毫秒），防止高频动作或拟声刷屏。
    pub const fn cooldown_ms(self) -> u64 {
        match self {
            SoundCue::Meow => 4_000,
            SoundCue::Purr => 3_000,
            SoundCue::Chirp => 2_500,
            SoundCue::Sneeze | SoundCue::Yawn => 6_000,
            SoundCue::Jump | SoundCue::Land | SoundCue::Pounce => 350,
            SoundCue::BoxRustle => 600,
            SoundCue::KeyTap => 80,
            SoundCue::EngraveTick | SoundCue::EraseTick => 50,
            SoundCue::Chime => 1_000,
            SoundCue::Munch => 550,
            SoundCue::TreatMeow => 900,
        }
    }

    /// 放宽至 45ms 全局最小间隔的轻快按键/刻字类音效。
    pub const fn global_gap_ms(self) -> u64 {
        match self {
            SoundCue::KeyTap | SoundCue::EngraveTick | SoundCue::EraseTick => {
                FAST_GLOBAL_MIN_GAP_MS
            }
            _ => GLOBAL_MIN_GAP_MS,
        }
    }
}

const _: () = {
    let mut i = 0;
    while i < SOUND_CUE_COUNT {
        assert!(SoundCue::ALL[i].index() == i);
        i += 1;
    }
};

/// 声音门控判定所需的当前环境上下文。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SoundGateContext {
    /// 是否处于静默（全屏或会议）策略（`AmbientPolicy::Quiet`）。
    pub quiet: bool,
    /// 是否开启勿扰模式。
    pub do_not_disturb: bool,
    /// 是否处于密码框聚焦或隐私捂眼期间。
    pub password_focus: bool,
    /// 是否处于开箱引导流程（允许播放开箱与刻名牌音效，除非勿扰或密码框）。
    pub onboarding: bool,
}

impl SoundGateContext {
    /// 当前环境是否允许发声。
    pub const fn allows_sound(self) -> bool {
        if self.do_not_disturb || self.password_focus {
            return false;
        }
        if self.quiet && !self.onboarding {
            return false;
        }
        true
    }
}

/// 零堆分配、确定性声音门控与冷却节流器（由 `World` 持有，按 `MonoMs` 推进）。
#[derive(Debug, Clone, Default)]
pub struct SoundGate {
    last_any: Option<MonoMs>,
    last_by_cue: [Option<MonoMs>; SOUND_CUE_COUNT],
}

impl SoundGate {
    pub const fn new() -> Self {
        Self {
            last_any: None,
            last_by_cue: [None; SOUND_CUE_COUNT],
        }
    }

    /// 按静音门控、全局最小间隔与分音效冷却决定是否发射 `Effect::PlaySound`。
    pub fn try_emit(
        &mut self,
        cue: SoundCue,
        gain: f32,
        now: MonoMs,
        ctx: SoundGateContext,
    ) -> Option<Effect> {
        if !ctx.allows_sound() || !gain.is_finite() || gain <= 0.0 {
            return None;
        }
        if let Some(prev) = self.last_any
            && now.0.saturating_sub(prev.0) < cue.global_gap_ms()
        {
            return None;
        }
        let idx = cue.index();
        if let Some(prev) = self.last_by_cue[idx]
            && now.0.saturating_sub(prev.0) < cue.cooldown_ms()
        {
            return None;
        }
        self.last_any = Some(now);
        self.last_by_cue[idx] = Some(now);
        Some(Effect::PlaySound {
            cue,
            gain: gain.clamp(0.0, 1.0),
        })
    }
}

#[cfg(test)]
mod tests;
