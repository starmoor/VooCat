//! 开机自启：写入或删除当前用户的 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\VooCat`。
//! 不需要管理员权限，免安装单 exe 直接生效，见 ADR-011。

use std::{io, path::Path};

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

use crate::to_wide;

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "VooCat";

/// 注册表句柄 RAII 守卫，保证任意错误分支都成对关闭句柄。
struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: 本守卫独占持有打开的注册表句柄。
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

/// 拼出写进 Run 注册表项的命令行：给路径加双引号，避免空格截断。
pub(crate) fn format_run_command(exe: &Path) -> String {
    format!("\"{}\" run", exe.display())
}

fn reg_err(code: WIN32_ERROR) -> io::Error {
    io::Error::from_raw_os_error(code.0 as i32)
}

/// 查询当前用户是否已配置 VooCat 开机自启。
pub fn is_enabled() -> io::Result<bool> {
    let subkey = to_wide(RUN_SUBKEY);
    let value = to_wide(VALUE_NAME);
    let mut hkey = HKEY::default();
    // SAFETY: subkey 以 0 结尾，hkey 交给 RegKeyGuard 负责关闭。
    let open = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if open == ERROR_FILE_NOT_FOUND {
        return Ok(false);
    }
    if open != WIN32_ERROR(0) {
        return Err(reg_err(open));
    }
    let _guard = RegKeyGuard(hkey);
    let mut bytes = 0u32;
    let query = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value.as_ptr()),
            None,
            None,
            None,
            Some(&mut bytes),
        )
    };
    if query == ERROR_FILE_NOT_FOUND {
        return Ok(false);
    }
    if query != WIN32_ERROR(0) {
        return Err(reg_err(query));
    }
    Ok(bytes > 2)
}

/// 打开或关闭当前用户的开机自启项。
pub fn set_enabled(enabled: bool) -> io::Result<()> {
    // 先取 exe 路径，失败时不会提前打开注册表句柄。
    let wide_cmd = if enabled {
        let exe = std::env::current_exe()?;
        Some(to_wide(&format_run_command(&exe)))
    } else {
        None
    };
    let subkey = to_wide(RUN_SUBKEY);
    let value = to_wide(VALUE_NAME);
    let mut hkey = HKEY::default();
    // SAFETY: subkey 以 0 结尾，hkey 交给 RegKeyGuard 负责关闭。
    let open = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if open != WIN32_ERROR(0) {
        return Err(reg_err(open));
    }
    let _guard = RegKeyGuard(hkey);
    if let Some(wide) = wide_cmd {
        let raw = unsafe {
            std::slice::from_raw_parts(wide.as_ptr() as *const u8, std::mem::size_of_val(&*wide))
        };
        let status =
            unsafe { RegSetValueExW(hkey, PCWSTR(value.as_ptr()), Some(0), REG_SZ, Some(raw)) };
        if status == WIN32_ERROR(0) {
            Ok(())
        } else {
            Err(reg_err(status))
        }
    } else {
        let status = unsafe { RegDeleteValueW(hkey, PCWSTR(value.as_ptr())) };
        if status == WIN32_ERROR(0) || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(reg_err(status))
        }
    }
}
