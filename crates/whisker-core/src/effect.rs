//! 内核输出效果。内核不碰 OS，想做什么都通过 Effect 交给平台层执行，headless 测试里只断言效果。

use crate::{geom::Point, logging::LogLevel, perceive::FocusSpan};

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Log {
        level: LogLevel,
        target: String,
        message: String,
    },
    Quit {
        code: i32,
    },
    /// 把窗口左上角挪到屏幕上的某点。
    MoveWindow {
        pos: Point,
    },
    /// 是否让鼠标事件穿透到下层窗口。
    SetClickThrough {
        on: bool,
    },
    /// 拖动期间要抓住鼠标，否则光标滑出窗口就收不到松开事件。
    CaptureMouse {
        on: bool,
    },
    /// 画面变了，重新渲染并上屏。
    Present,
    /// 在光标处弹出菜单。
    ShowMenu,
    /// 切换原生实时数值调试窗口。
    ShowDebug,
    /// 打开原生设置面板。
    ShowSettings,
    /// 右键菜单选择了「再看一次开箱」。
    ReplayOnboard,
    /// 开箱进度变化，持久化到 `config/onboard.json`（重播模式不发）。
    OnboardProgress(crate::onboard::OnboardProgressFlags),
    /// 第三幕确认名字，写入 `config/persona.toml`（重播模式不发）。
    OnboardSaveName {
        name: String,
    },
    /// 第四幕探活通过或「先留着」，写入 `config/llm.toml` 并重载大模型（重播模式不发）。
    OnboardSaveLlm,
    /// 一个焦点时段定稿了，交给持久化。只有传感器中枢会真的写盘。
    RecordUsage(FocusSpan),
    /// 猫想说一句话，说话时顺手做的动作内核已经做了。`text` 只有手动提醒才有内容，而且已经说了；
    /// 别的原因它是空的，话由运行时去问 mod 的 speech 钩子，拿到什么就用 `World::say` 说出来，
    /// 配了大模型时再交给它换说法。一个 mod 都没装、又没配大模型，猫就只做动作不说话。
    Speak {
        text: String,
        /// 这句原本要显示多久，毫秒。大模型换的说法隔了几秒才到，一般也更长，运行时拿它当下限，不照搬。
        ms: u64,
        reason: crate::mind::Reason,
    },
    /// 播放一条轻量语义音效；平台层结合全局音量、静音状态与异步播放后端执行，静默失败不阻塞主循环。
    PlaySound {
        cue: crate::sound::SoundCue,
        /// 相对增益（0.0..=1.0），用于区分轻重反馈。
        gain: f32,
    },
}
