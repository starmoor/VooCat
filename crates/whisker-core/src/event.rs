//! 内核输入事件。平台层、IO 线程、mod、大模型的一切输入都归一成 Event，内核只吃这一种。

use crate::time::MonoMs;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// 节拍。数值演化、定时器、行为超时都靠它推进。
    Tick { now: MonoMs },
    /// 用户从菜单或命令行要求退出。
    Quit { reason: String },
}
