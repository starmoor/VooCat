//! 鼠标与键盘的原始输入查询。R1 只有光标位置，全局钩子与空闲时间在 R2 加。

use std::io;

use whisker_core::geom::Point;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::to_io;

pub fn cursor_pos() -> io::Result<Point> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.map_err(to_io)?;
    Ok(Point::new(p.x, p.y))
}
