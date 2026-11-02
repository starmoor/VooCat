//! 声音系统内核契约：纯语义音效提示枚举 `SoundCue`（零外部依赖、零 OS API）。
//! 具体冷却/门控策略由内核状态机决定，音频合成与平台播放分别位于 `whisker-platform` 与各平台后端。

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
}

impl SoundCue {
    /// 全部内置音效类型，供合成器预热、单测与回归遍历使用。
    pub const ALL: [SoundCue; 13] = [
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
    ];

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
        }
    }
}
