//! 内核输出效果。内核不碰 OS，想做什么都通过 Effect 交给平台层执行，headless 测试里只断言效果。

use crate::logging::LogLevel;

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
}
