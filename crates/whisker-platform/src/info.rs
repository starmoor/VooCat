//! 平台查到的静态事实：会话、内存。全是纯数据，不含任何 OS 类型，方便落日志与断言。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionInfo {
    /// OS 会话号。Windows 上 SSH 落在 0，桌面会话从 1 起。
    pub id: u32,
    /// 是否跑在能看到桌面的交互会话里。false 时窗口没人看得见，钩子也收不到真实输入。
    pub interactive: bool,
    /// 进程是否带管理员权限。
    pub elevated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryInfo {
    pub working_set_bytes: u64,
    pub private_bytes: u64,
}
