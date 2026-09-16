//! 会话与权限：进程在哪个会话、是否在交互桌面、是否提权。SSH 会话里 interactive 为 false。

use std::io;

use whisker_platform::info::SessionInfo;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::StationsAndDesktops::{
    GetProcessWindowStation, GetUserObjectInformationW, UOI_NAME,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcessToken};

use crate::to_io;

/// 每个交互登录会话的窗口站都叫这个名字，服务与 SSH 会话的不是。
const INTERACTIVE_WINSTA: &str = "WinSta0";

pub fn session_info() -> io::Result<SessionInfo> {
    let mut id = 0u32;
    unsafe {
        ProcessIdToSessionId(GetCurrentProcessId(), &mut id).map_err(to_io)?;
    }
    let interactive = window_station_name()? == INTERACTIVE_WINSTA;
    let elevated = is_elevated()?;
    Ok(SessionInfo {
        id,
        interactive,
        elevated,
    })
}

fn window_station_name() -> io::Result<String> {
    unsafe {
        let sta = GetProcessWindowStation().map_err(to_io)?;
        // 进程窗口站的句柄由系统持有，不要 CloseHandle。
        let mut buf = [0u16; 256];
        let mut needed = 0u32;
        GetUserObjectInformationW(
            HANDLE(sta.0),
            UOI_NAME,
            Some(buf.as_mut_ptr().cast()),
            std::mem::size_of_val(&buf) as u32,
            Some(&mut needed),
        )
        .map_err(to_io)?;
        let len = needed as usize / 2;
        let len = len.min(buf.len());
        let len = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
        Ok(String::from_utf16_lossy(&buf[..len]))
    }
}

fn is_elevated() -> io::Result<bool> {
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).map_err(to_io)?;
    }
    let mut elev = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    let result = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elev as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    unsafe {
        let _ = CloseHandle(token);
    }
    result.map_err(to_io)?;
    Ok(elev.TokenIsElevated != 0)
}
