//! Platform trait。内核与运行时只通过它拿事实、下命令，拿到的都是纯数据，失败走 io::Error。
//! 窗口与控制通道的创建入口也在这里，运行时因此不依赖任何具体平台。

use std::io;

use crate::info::{MemoryInfo, Monitor, SessionInfo};
use crate::surface::Surface;
use whisker_core::geom::{Point, Rect};
use whisker_core::time::UnixMs;
use whisker_render::frame::Frame;

/// 控制通道收到一行请求后调它，拿到一行回复。可以阻塞等主循环。
pub type ControlHandler = Box<dyn Fn(&str) -> String + Send>;

/// 已经占住名字的控制通道，等 `serve` 开始接客。
pub trait ControlListener: Send {
    /// 阻塞循环，每条请求交给 handler。只有出错才返回。
    fn serve(self: Box<Self>, handler: ControlHandler) -> io::Result<()>;
}

pub trait Platform: Send + Sync {
    /// 平台名，进日志用：`windows`、`macos`、`headless`。
    fn name(&self) -> &'static str;

    fn session(&self) -> io::Result<SessionInfo>;

    fn memory(&self) -> io::Result<MemoryInfo>;

    /// 某个墙钟时刻的本地时区偏移，单位秒。夏令时由平台处理。
    fn local_offset_secs(&self, unix: UnixMs) -> i32;

    /// 显示器列表。坐标是物理像素，前提是进程声明了按显示器 DPI 感知。
    fn monitors(&self) -> io::Result<Vec<Monitor>>;

    /// 光标在虚拟屏幕上的位置，物理像素。
    fn cursor_pos(&self) -> io::Result<Point>;

    /// 建宠物窗口并显示。位置与尺寸是物理像素。
    fn open_surface(&self, pos: Point, size: Point) -> io::Result<Box<dyn Surface>>;

    /// 占住 id 对应的控制通道。占不住就报错，最常见的原因是同名通道已存在，等于同 id 的实例已在跑。
    /// 运时不区分原因，一律按“已在跑”处理，退出码 3。
    fn open_control(&self, id: &str) -> io::Result<Box<dyn ControlListener>>;

    /// 当控制通道的客户端问一句。会阻塞到对端回话或断开，超时由调用方兜。
    fn control_request(&self, id: &str, line: &str) -> io::Result<String>;

    /// 把屏幕上一块矩形抓成画面。没有桌面的会话里抓不到东西。
    fn capture_region(&self, region: Rect) -> io::Result<Frame>;

    /// 左键此刻是否按着。拖动时兜底用：抓不到窗口外的松开事件，就靠它发现已经松手。
    /// 没有输入桌面时恒为 false。
    fn left_button_down(&self) -> io::Result<bool>;
}
