//! Surface：宠物窗口的抽象。运行时只认这个 trait，Windows 与 macOS 各自实现。
//! UiEvent 是窗口消息翻成的纯数据，同样不含任何 OS 类型。

use std::io;

use whisker_core::geom::{Point, Rect};
use whisker_core::perceive::MouseKind;
use whisker_render::frame::Frame;

use crate::info::{SensorReport, SessionEvent};

/// 运行时从窗口层收到的事。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiEvent {
    /// 光标相对窗口左上角的位置，物理像素。
    Cursor {
        x: i32,
        y: i32,
    },
    LeftDown {
        x: i32,
        y: i32,
    },
    LeftUp {
        x: i32,
        y: i32,
    },
    /// 双击宠物窗口（坐标相对窗口左上角，物理像素），用于唤起桌面内联快捷聊天栏。
    LeftDoubleClick {
        x: i32,
        y: i32,
    },
    RightUp {
        x: i32,
        y: i32,
    },
    Close,
    /// 系统关机、注销或强制结束会话（立即退出，跳过离场动画）。
    Shutdown,
    /// 全局鼠标活动。Move 事件在一批里至多一条，坐标是最新位置。
    Mouse {
        kind: MouseKind,
        x: i32,
        y: i32,
    },
    /// 一次按键。只报有，不带键码。
    Key,
    /// 前台窗口换了，具体是谁由运行时问 Platform。
    ForegroundChanged,
    /// 锁屏、解锁、远程连接或断开、睡眠与唤醒。
    Lifecycle(SessionEvent),
    /// 显示器分辨率或缩放变了。
    DisplayChanged,
    /// 右键点了系统托盘图标，弹出托盘菜单。
    TrayMenu,
    /// 光标悬停在系统托盘图标上，弹出或刷新迷你状态浮卡。
    TrayHover,
    /// 双击了系统托盘图标，直接打开设置面板。
    OpenSettings,
}

/// 窗口只在创建它的线程上用，所以不要求 Send。
pub trait Surface {
    /// 等消息或超时，把积压的消息全部派发掉。返回 false 表示窗口已销毁，主循环该退出。
    fn pump(&mut self, timeout_ms: u32) -> bool;

    /// 取走积压的窗口事件。只能在主线程调。
    fn drain(&mut self) -> Vec<UiEvent>;

    /// 窗口在虚拟屏幕上的矩形。
    fn rect(&self) -> io::Result<Rect>;

    /// 把一帧画上屏。帧的尺寸与窗口不同时先改窗口尺寸，运行时靠这一点跟随 DPI 变化。
    fn present(&mut self, frame: &Frame) -> io::Result<()>;

    fn move_to(&mut self, pos: Point) -> io::Result<()>;

    /// 打开后鼠标事件直接落到下层窗口。
    fn set_click_through(&mut self, on: bool) -> io::Result<()>;

    /// 拖动期间抓住鼠标，光标滑出窗口也收得到松开事件。
    /// Win32 只让前台窗口抓到窗口以外的鼠标：不抢焦点的窗口光标一出去就收不到消息，
    /// 松开落在窗外时运行时等不到 LeftUp，这条路径未实测。
    fn capture_mouse(&mut self, on: bool);

    /// 在光标处弹出菜单，返回选中项的下标。调用期间自己跑模态循环。
    /// `"-"` 渲染为不可选分隔线，`"[x] "` 前缀渲染为原生勾选并剥离前缀。
    fn popup_menu(&mut self, items: &[&str]) -> io::Result<Option<usize>>;

    /// 所在显示器的缩放，96 DPI 为 1.0。
    fn dpi_scale(&self) -> f32;

    /// 抓窗口在屏幕上合成后的样子。给验证用，截不到真实桌面时至少能看到自己画了什么。
    fn snapshot(&self) -> io::Result<Frame>;

    /// 开始接收全局输入、前台窗口切换、会话与电源事件。必须在窗口线程上调。
    /// 没有交互桌面时可能失败，失败后窗口照常工作，只是不再感知外界。
    fn start_sensors(&mut self) -> io::Result<SensorReport>;

    /// 把全局钩子重新装一遍。主循环卡过一次之后调：低级钩子的回调跑在窗口线程上，
    /// 线程停顿超过系统的超时，Windows 会悄悄把钩子摘掉，之后猫再也收不到键鼠。
    /// 没有传感器的平台什么都不做。
    fn rearm_sensors(&mut self) -> io::Result<()> {
        Ok(())
    }
}
