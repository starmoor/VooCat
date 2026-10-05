//! 平台查到的事实：会话、内存、显示器、前台窗口、可见窗口快照、会话事件、感知器报告。
//! 全是纯数据，不含任何 OS 类型，方便落日志与断言。

use whisker_core::geom::{Point, Rect};
pub use whisker_core::terrain::TrackedWindow;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monitor {
    /// 整块屏幕。
    pub bounds: Rect,
    /// 去掉任务栏之后的可用区域。
    pub work: Rect,
    pub primary: bool,
}

impl Monitor {
    /// 含着这个点的显示器下标。落在缝隙里时取边缘离它最近的。
    pub fn index_containing(monitors: &[Monitor], p: Point) -> Option<usize> {
        monitors
            .iter()
            .position(|m| m.bounds.contains(p))
            .or_else(|| {
                monitors
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, m)| m.bounds.edge_distance_sq(p))
                    .map(|(i, _)| i)
            })
    }

    /// 含着这个点的显示器。落在缝隙里时取离它最近的。
    pub fn containing(monitors: &[Monitor], p: Point) -> Option<&Monitor> {
        monitors.get(Self::index_containing(monitors, p)?)
    }

    pub fn primary(monitors: &[Monitor]) -> Option<&Monitor> {
        monitors
            .iter()
            .find(|m| m.primary)
            .or_else(|| monitors.first())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitors() -> Vec<Monitor> {
        vec![
            Monitor {
                bounds: Rect::new(0, 0, 1920, 1080),
                work: Rect::new(0, 0, 1920, 1040),
                primary: true,
            },
            Monitor {
                bounds: Rect::new(1920, 0, 2560, 1440),
                work: Rect::new(1920, 0, 2560, 1400),
                primary: false,
            },
        ]
    }

    #[test]
    fn containing_picks_hit_then_nearest() {
        let m = monitors();
        assert!(
            Monitor::containing(&m, Point::new(100, 100))
                .unwrap()
                .primary
        );
        assert!(
            !Monitor::containing(&m, Point::new(3000, 100))
                .unwrap()
                .primary
        );
        // 缝隙里的点按到边缘的距离算：刚出主屏右缘、正对副屏的点归副屏。
        assert!(
            !Monitor::containing(&m, Point::new(1910, 1150))
                .unwrap()
                .primary
        );
        // 主屏正下方的点还是离主屏近。
        assert!(
            Monitor::containing(&m, Point::new(500, 1300))
                .unwrap()
                .primary
        );
        assert!(Monitor::containing(&[], Point::new(0, 0)).is_none());
    }

    #[test]
    fn primary_falls_back_to_first() {
        let mut m = monitors();
        assert!(Monitor::primary(&m).unwrap().primary);
        m[0].primary = false;
        assert_eq!(Monitor::primary(&m).unwrap().bounds.x, 0);
    }
}

/// 当前前台窗口的事实，还没分类。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundInfo {
    /// 进程的可执行文件完整路径。
    pub exe_path: String,
    pub title: String,
    pub pid: u32,
    /// 前台窗口的屏幕矩形，物理像素。查不到时为 None。
    pub rect: Option<Rect>,
}

/// 枚举出来的一个可见顶层窗口，还没分类。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawWindow {
    /// 平台给的标识，拿它当句柄用。
    pub id: u64,
    pub rect: Rect,
    pub title: String,
    /// 所属程序的可执行文件路径。读不到时是空串，比如系统进程没有权限，调用方要能分类空路径。
    pub exe_path: String,
    pub pid: u32,
    pub minimized: bool,
}

/// 会话与电源的硬边界。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEvent {
    Lock,
    Unlock,
    RemoteConnect,
    RemoteDisconnect,
    Suspend,
    Resume,
}

/// 感知器开到了哪几项。没开到的不影响窗口工作，只是猫不再感知那一方面。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SensorReport {
    /// 全局鼠标活动。
    pub input: bool,
    /// 键盘活动量。没有它就只按鼠标判断活跃度。
    pub keyboard: bool,
    /// 前台窗口切换。
    pub foreground: bool,
    /// 锁屏、解锁、远程连接与断开的通知。
    pub session: bool,
}
