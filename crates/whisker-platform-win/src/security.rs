//! 管道的安全描述符：只许本用户、SYSTEM 与管理员连上来。
//! 默认描述符放行本机所有账户，那样任何进程都能让实例退出，或借截图往任意路径写文件。

use std::{io, mem::size_of};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{BOOL, PCWSTR, PWSTR};

use crate::{to_io, to_wide};

/// 给 `CreateNamedPipeW` 用的安全属性。描述符由系统分配、这里释放，对象要活到建完管道之后。
/// 默认值不带描述符，沿用系统默认。
#[derive(Default)]
pub struct PipeSecurity {
    descriptor: Option<PSECURITY_DESCRIPTOR>,
}

impl PipeSecurity {
    /// 只放行当前用户。查不到自己的 SID 时返回 Err，由调用方决定是否退回系统默认。
    pub fn for_current_user() -> io::Result<PipeSecurity> {
        let sid = current_user_sid()?;
        let sddl = format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{sid})");
        let wide = to_wide(&sddl);
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: 字符串在本函数期间活着；描述符由系统分配，失败时不写入。
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(wide.as_ptr()),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .map_err(to_io)?;
        }
        Ok(PipeSecurity {
            descriptor: Some(descriptor),
        })
    }

    /// 交给 `CreateNamedPipeW` 的属性。None 表示沿用系统默认。
    pub fn attributes(&self) -> Option<SECURITY_ATTRIBUTES> {
        self.descriptor.map(|descriptor| SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: BOOL(0),
        })
    }
}

impl Drop for PipeSecurity {
    fn drop(&mut self) {
        // SAFETY: 描述符由 ConvertStringSecurityDescriptor 分配，只在这里释放一次。
        if let Some(descriptor) = self.descriptor.take() {
            unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
        }
    }
}

/// 当前进程用户的 SID 字符串，形如 `S-1-5-21-...`。
fn current_user_sid() -> io::Result<String> {
    // SAFETY: 令牌句柄成对开关，缓冲区与输出字符串都在本函数内处理。
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).map_err(to_io)?;
        let mut buffer = Vec::<u8>::new();
        let mut capacity = 128usize;
        let info = loop {
            buffer.resize(capacity, 0);
            let mut returned = 0u32;
            let result = GetTokenInformation(
                token,
                TokenUser,
                Some(buffer.as_mut_ptr().cast()),
                capacity as u32,
                &mut returned,
            );
            match result {
                Ok(()) => break buffer.as_ptr() as *const TOKEN_USER,
                Err(_) if capacity < 4096 => capacity *= 2,
                Err(e) => {
                    let _ = CloseHandle(token);
                    return Err(to_io(e));
                }
            }
        };
        let mut text = PWSTR::null();
        let converted = ConvertSidToStringSidW((*info).User.Sid, &mut text);
        let _ = CloseHandle(token);
        converted.map_err(to_io)?;
        let sid = text
            .to_string()
            .map_err(|e| io::Error::other(format!("SID 转字符串失败：{e}")))?;
        LocalFree(Some(HLOCAL(text.0 as *mut core::ffi::c_void)));
        Ok(sid)
    }
}
