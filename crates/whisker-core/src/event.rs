//! 内核输入事件。平台层、IO 线程、mod、大模型的一切输入都归一成 Event，内核只吃这一种。

use crate::{geom::Point, time::MonoMs};

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// 节拍。数值演化、动画、定时器都靠它推进。
    Tick {
        now: MonoMs,
    },
    /// 光标位置。`on_body` 表示它压在窗口里不透明的像素上，由持有画面的一方算好传进来。
    Cursor {
        pos: Point,
        on_body: bool,
    },
    /// 用户在猫身上按下左键。
    DragStart {
        pos: Point,
    },
    /// 拖动中窗口该跟着走的增量。
    DragDelta {
        dx: i32,
        dy: i32,
    },
    DragEnd,
    /// 布局变了：窗口尺寸、可活动范围、头部中心在窗口内的位置。
    Layout {
        size: Point,
        work: crate::geom::Rect,
        head_offset: Point,
    },
    /// 用户要求弹出菜单。
    MenuRequest,
    /// 用户在菜单里选了第几项。
    Menu {
        item: usize,
    },
    /// 用户从菜单或命令行要求退出。
    Quit {
        reason: String,
    },
}
