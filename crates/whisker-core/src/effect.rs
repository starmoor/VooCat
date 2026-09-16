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
    /// 一个焦点时段定稿了，交给持久化。只有传感器中枢会真的写盘。
    RecordUsage(FocusSpan),
}
