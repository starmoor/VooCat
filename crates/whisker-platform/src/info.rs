//! 平台查到的静态事实：会话、内存、显示器。全是纯数据，不含任何 OS 类型，方便落日志与断言。

use whisker_core::geom::{Point, Rect};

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
