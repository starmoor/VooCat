//! Platform trait。内核与运行时只通过它拿事实、下命令，拿到的都是纯数据，失败走 io::Error。
//! 窗口与控制通道的创建入口也在这里，运行时因此不依赖任何具体平台。

use std::io;

use crate::info::{ForegroundInfo, MemoryInfo, Monitor, RawWindow, SessionInfo, TrackedWindow};
use crate::surface::Surface;
use whisker_core::geom::{Point, Rect};
use whisker_core::time::UnixMs;
use whisker_render::frame::Frame;

/// 控制通道收到一行请求后调它，拿到一行回复。可以阻塞等主循环。
pub type ControlHandler = Box<dyn Fn(&str) -> String + Send>;

/// 独占着的跨进程命名锁。丢掉它就释放。
pub trait NamedLock: Send {}

/// 已经占住名字的控制通道，等 `serve` 开始接客。
pub trait ControlListener: Send {
    /// 阻塞循环，每条请求交给 handler。只有出错才返回。
    fn serve(self: Box<Self>, handler: ControlHandler) -> io::Result<()>;
}

pub trait Platform: Send + Sync {
    /// 平台名，进日志用：`windows`、`macos`、`headless`。
    fn name(&self) -> &'static str;

    /// 当前平台的只读能力快照（默认返回 `Headless` 保底能力）。
    fn capabilities(&self) -> crate::capabilities::PlatformCapabilities {
        crate::capabilities::PlatformCapabilities::headless()
    }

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
    /// 运行时不区分原因，一律按“已在跑”处理，退出码 3。
    fn open_control(&self, id: &str) -> io::Result<Box<dyn ControlListener>>;

    /// 当控制通道的客户端问一句。会阻塞到对端回话或断开，超时由调用方兜。
    fn control_request(&self, id: &str, line: &str) -> io::Result<String>;

    /// 把屏幕上一块矩形抓成画面。没有桌面的会话里抓不到东西。
    fn capture_region(&self, region: Rect) -> io::Result<Frame>;

    /// 左键此刻是否按着。拖动时兜底用：抓不到窗口外的松开事件，就靠它发现已经松手。
    /// 没有输入桌面时恒为 false。
    fn left_button_down(&self) -> io::Result<bool>;

    /// 当前前台窗口。没有前台窗口，或者读不到它属于哪个进程时是 None。
    fn foreground(&self) -> io::Result<Option<ForegroundInfo>>;

    /// 当前获得焦点的控件是不是密码框。只读控件属性，不读任何内容；查不到时返回 false。
    fn focused_is_password(&self) -> io::Result<bool>;

    /// 可见顶层窗口的快照，按 Z 序自顶向下排列（物理像素，供单向平台遮挡减法使用）。
    /// 本进程窗口、桌面本身、没标题的、工具窗口与被合成器隐藏的均已排除；`minimized` 窗口仍可能出现但矩形不可信。
    /// 并发销毁/重排等异常时必须返回 `Err`，绝不交回残缺列表（调用方沿用上一张快照）。
    fn visible_windows(&self) -> io::Result<Vec<RawWindow>>;

    /// 按窗口句柄整数查询单个窗口的瞬时几何与可见态（快通道 100ms 随窗跟踪用）。
    /// 窗口不存在或句柄非法返回 `Ok(None)`；异常失败返回 `Err`，调用方应沿用上一拍状态。
    /// 注意：凡是 `visible_windows` 可能返回非空的平台都必须覆写本方法，否则猫站上窗顶 240ms 后会被快通道误判窗口关闭而掉落。
    fn window_rect(&self, _id: u64) -> io::Result<Option<TrackedWindow>> {
        Ok(None)
    }

    /// 距上一次键鼠输入过了多久，毫秒。
    fn last_input_ms(&self) -> io::Result<u64>;

    /// 系统启动时刻的墙钟毫秒，用来发现“电脑重启过”。
    fn boot_time(&self) -> io::Result<UnixMs>;

    /// 试着独占一个跨进程的名字。已经有别人拿着时返回 None，不等待。
    fn try_lock(&self, name: &str) -> io::Result<Option<Box<dyn NamedLock>>>;

    /// 查询当前用户登录时是否已配置开机自启。
    fn autostart_status(&self) -> io::Result<bool> {
        Ok(false)
    }

    /// 写入或删除当前用户的开机自启项。
    fn set_autostart(&self, _enabled: bool) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "当前平台不支持开机自启",
        ))
    }

    /// 打开原生设置面板，用户点保存返回变更集，取消返回 None。
    fn open_settings_dialog(
        &self,
        _view: &crate::settings::SettingsView,
    ) -> io::Result<Option<crate::settings::SettingsPatch>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "当前平台不支持原生设置面板",
        ))
    }

    /// 非阻塞打开原生设置面板；支持该能力的平台返回 `Ok(true)`，不支持的返回 `Ok(false)` 走同步兜底。
    fn open_settings_modeless(&self, _view: &crate::settings::SettingsView) -> io::Result<bool> {
        Ok(false)
    }

    /// 轮询非阻塞设置面板是否已关闭：`Some(Some(patch))` 为保存，`Some(None)` 为取消，`None` 为仍在打开或未打开。
    fn poll_settings_modeless(&self) -> Option<Option<crate::settings::SettingsPatch>> {
        None
    }

    /// 切换原生实时数值调试窗口的显示状态。
    fn toggle_debug_window(&self) -> io::Result<()> {
        Ok(())
    }

    /// 调试窗口是否正在显示。
    fn is_debug_window_open(&self) -> bool {
        false
    }

    /// 若调试窗口正在显示，刷新其中的实时数值。
    fn update_debug_window(&self, _snap: &crate::debug::DebugSnapshot) {}

    /// 取走用户在调试窗口里触发的编辑或动作指令。
    fn drain_debug_actions(&self) -> Vec<crate::debug::DebugAction> {
        Vec::new()
    }

    /// 同步开箱交互窗的显示模式与内容（隐藏、第三幕铭牌输入、第四幕呼叫喵星表单）。
    fn sync_onboard_ui(&self, _mode: &crate::onboard::OnboardUiMode) {}

    /// 取走用户在开箱交互窗里触发的操作。
    fn drain_onboard_ui_actions(&self) -> Vec<crate::onboard::OnboardUiAction> {
        Vec::new()
    }

    /// 在宠物锚点附近打开或聚焦桌面内联快捷聊天栏（不支持的平台默认空操作）。
    fn open_chat_input(&self, _anchor: Point, _hint: &str) -> io::Result<()> {
        Ok(())
    }

    /// 关闭桌面内联快捷聊天栏。
    fn close_chat_input(&self) {}

    /// 同步快捷聊天栏的忙碌态与状态提示文案。
    fn update_chat_input(&self, _busy: bool, _hint: &str) {}

    /// 取走用户在桌面内联快捷聊天栏提交的文本。
    fn drain_chat_input(&self) -> Vec<String> {
        Vec::new()
    }

    /// 播放一条语义音效（异步不阻塞 UI；不支持音频的平台默认空操作）。
    fn play_sound(
        &self,
        _cue: whisker_core::sound::SoundCue,
        _gain: f32,
        _volume: u8,
        _muted: bool,
    ) {
    }

    /// 将键盘与 IME 焦点拉回开箱第三幕铭牌输入层（解决点击透明区穿透后无法继续刻字的问题）。
    fn focus_onboard_nameplate(&self) {}

    /// 立即应用全局 UI 主题预设（不支持热切的平台默认空操作）。
    fn apply_ui_theme(&self, _preset: &str) {}

    /// 打开原生「猫咪属性面板」弹窗；用户切换主题时返回新预设键名，否则返回 `None`。
    fn open_cat_attributes(
        &self,
        _view: &crate::cat_attributes::CatAttributesView,
    ) -> io::Result<Option<String>> {
        Ok(None)
    }

    /// 非阻塞打开原生「猫咪属性面板」；支持的平台返回 `Ok(true)`，不支持的返回 `Ok(false)` 走同步兜底。
    fn open_cat_attributes_modeless(
        &self,
        _view: &crate::cat_attributes::CatAttributesView,
    ) -> io::Result<bool> {
        Ok(false)
    }

    /// 在系统托盘图标上方弹出或刷新非模态迷你「猫咪状态」悬停浮卡（不支持的平台默认空操作）。
    fn show_tray_status_card(&self, _view: &crate::cat_attributes::CatAttributesView) {}

    /// 隐藏系统托盘悬停状态浮卡（未显示时为空操作）。
    fn hide_tray_status_card(&self) {}

    /// 当前平台是否支持将发言气泡渲染到独立分层弹窗（脱离宠物缩放，仅跟随系统 DPI）。
    fn supports_standalone_bubble(&self) -> bool {
        false
    }

    /// 同步独立发言气泡窗口的位置、像素内容与是否可点击（`clickable = false` 时整窗鼠标穿透）。
    fn sync_speech_bubble(&self, _pos: Point, _frame: &Frame, _clickable: bool) -> io::Result<()> {
        Ok(())
    }

    /// 仅移动已显示的独立发言气泡窗口到新屏幕坐标（不重绘像素，供猫移动/拖拽时同步跟随）。
    fn move_speech_bubble(&self, _pos: Point) -> io::Result<()> {
        Ok(())
    }

    /// 隐藏独立发言气泡窗口（未显示时为空操作）。
    fn hide_speech_bubble(&self) {}

    /// 取走用户在独立发言气泡窗口内点击的局部物理像素坐标队列。
    fn drain_speech_bubble_clicks(&self) -> Vec<Point> {
        Vec::new()
    }
}
