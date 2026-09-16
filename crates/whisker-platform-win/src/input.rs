//! 鼠标的原始输入查询：光标位置与左键状态。全局键鼠活动在 `hooks`，空闲时长在 `idle`。

use std::io;

use whisker_core::geom::Point;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::to_io;

pub fn cursor_pos() -> io::Result<Point> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.map_err(to_io)?;
    Ok(Point::new(p.x, p.y))
}

/// 左键是否按着。当前桌面不是活动桌面时系统返回 0，也就是 false。
pub fn left_button_down() -> io::Result<bool> {
    // SAFETY: 只读全局键状态。
    let state = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) };
    Ok(state as u16 & 0x8000 != 0)
}
