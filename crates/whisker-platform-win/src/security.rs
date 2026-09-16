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
    /// 只放行当前用户。查不到自己的 SID 时退回“只许对象所有者”，仍然比系统默认严。
    pub fn for_current_user_or_owner() -> io::Result<PipeSecurity> {
        match current_user_sid() {
            Ok(sid) => {
                PipeSecurity::from_sddl(&format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{sid})"))
            }
            Err(e) => PipeSecurity::from_sddl(Self::OWNER_ONLY_SDDL).map_err(|fallback| {
                io::Error::other(format!(
                    "查不到自己的 SID（{e}），退回只许所有者也失败：{fallback}"
                ))
            }),
        }
    }

    /// OW 是“对象所有者”的通用 SID，管道由谁建成就归谁，不用事先知道用户 SID。
    const OWNER_ONLY_SDDL: &str = "D:P(A;;GA;;;OW)(A;;GA;;;SY)(A;;GA;;;BA)";

    fn from_sddl(sddl: &str) -> io::Result<PipeSecurity> {
        let wide = to_wide(sddl);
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
        // TOKEN_USER 里是一个指针，缓冲区得按指针宽度对齐。u8 的 Vec 只保证一字节对齐，
        // 现在的分配器碰巧给得多，但那是碰巧。
        let mut buffer = Vec::<usize>::new();
        let mut capacity = 128usize;
        let info = loop {
            buffer.resize(capacity / size_of::<usize>(), 0);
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
        // 先还掉系统分配的字符串再判转换结果，失败的那条路才不会漏掉它。
        let sid = text.to_string();
        LocalFree(Some(HLOCAL(text.0 as *mut core::ffi::c_void)));
        let sid = sid.map_err(|e| io::Error::other(format!("SID 转字符串失败：{e}")))?;
        Ok(sid)
    }
}
