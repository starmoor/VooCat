//! 进程内存占用。给 status 与 selftest 报数，判断“内存占用低”靠它。

use std::io;

use whisker_platform::info::MemoryInfo;
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::GetCurrentProcess;

use crate::to_io;

pub fn memory_info() -> io::Result<MemoryInfo> {
    let mut c = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    unsafe {
        // EX 结构是基本结构的超集，cb 传 EX 的大小系统就会填满 PrivateUsage。
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut c as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
            c.cb,
        )
        .map_err(to_io)?;
    }
    Ok(MemoryInfo {
        working_set_bytes: c.WorkingSetSize as u64,
        private_bytes: c.PrivateUsage as u64,
    })
}
