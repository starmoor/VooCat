//! 用户空闲时长：系统报告的距上一次键鼠输入过了多久。

use std::{io, mem::size_of};

use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

pub fn idle_ms() -> io::Result<u64> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: info 是本栈帧上的合法结构。
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return Err(io::Error::last_os_error());
    }
    // dwTime 是 32 位滴答数，与 GetTickCount 同一位宽，相减自然处理回绕。
    Ok(u64::from(
        unsafe { GetTickCount() }.wrapping_sub(info.dwTime),
    ))
}
