//! 命名互斥量：多个实例之间抢“唯一写者”这类角色。拿到的人独占，进程退出时系统自动释放。

use std::io;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, SetLastError, WIN32_ERROR,
};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex};
use windows::core::PCWSTR;

use crate::to_io;

pub struct NamedLock {
    /// 句柄按整数存，好让锁能跨线程移动。
    /// 但 ReleaseMutex 只认持有它的线程：换线程丢的话释放会失败，锁要等原线程退出才放开。
    raw: isize,
}

impl whisker_platform::platform::NamedLock for NamedLock {}

/// 试着独占一个名字。互斥量已经在就返回 None，不等待。
/// bInitialOwner 只在真正建出互斥量的那一次生效，名字已存在时拿不到所有权。
/// 没抢到的人立刻关句柄，所以“名字还在”就等于“建它的那个进程还活着、还拿着”。
/// 遗弃的那份要等所有句柄关掉才消失，这里不捡。
pub fn try_acquire(name: &str) -> io::Result<Option<NamedLock>> {
    let wide = crate::to_wide(name);
    // SAFETY: 名字在本函数期间活着，句柄要么交还给调用方要么在这里关闭。
    unsafe {
        SetLastError(WIN32_ERROR(0));
        let handle = CreateMutexW(None, true, PCWSTR(wide.as_ptr())).map_err(to_io)?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return Ok(None);
        }
        Ok(Some(NamedLock {
            raw: handle.0 as isize,
        }))
    }
}

impl Drop for NamedLock {
    fn drop(&mut self) {
        // SAFETY: 句柄由 try_acquire 得到并独占持有。
        unsafe {
            let handle = HANDLE(self.raw as *mut core::ffi::c_void);
            let _ = ReleaseMutex(handle);
            let _ = CloseHandle(handle);
        }
    }
}
