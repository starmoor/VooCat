//! 产品入口：解析子命令、初始化目录与日志，然后把活交给各 whisker crate。业务不写在这里。
//! 子模块导航：内置 mod `builtin`、命令行解析 `cli`、子命令 `commands`、崩溃清理 `crash`、数据目录迁移与指针 `data_dir`、多实例 `instances`、大模型配置与失败 `llm_config`/`llm_fail`、开箱逻辑 `onboard`、PNG 输出 `pngutil`、实例档案 `profile`、定时提醒 `reminders`、事件回放 `replay`、运行时主循环 `runtime`、应用设置 `settings`、自动更新 `updater`、使用记录 `usage_log`、使用回顾 `usage_summary`。

#![cfg_attr(not(test), deny(clippy::unwrap_used))]
#![cfg_attr(windows, windows_subsystem = "windows")]

mod builtin;
mod cli;
mod commands;
mod crash;
mod data_dir;
mod instances;
mod llm_config;
mod llm_fail;
mod onboard;
mod pngutil;
mod profile;
mod reminders;
mod replay;
mod runtime;
mod settings;
mod updater;
mod usage_log;
mod usage_summary;

fn main() {
    if let Ok(dirs) = whisker_core::paths::AppDirs::detect() {
        crash::install_panic_hook(dirs.home.join("logs"));
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let gui_launch = cfg!(windows) && args.is_empty();
    #[cfg(windows)]
    if !gui_launch {
        attach_parent_console_if_needed();
    }
    let effective_args = if gui_launch {
        vec!["run".to_string()]
    } else {
        args
    };
    let code = match cli::dispatch(&effective_args) {
        Ok(code) if gui_launch && code == runtime::EXIT_ALREADY_RUNNING => {
            #[cfg(windows)]
            show_win_dialog("VooCat", "VooCat 已经在运行中，请在系统托盘查看。", false);
            0
        }
        Ok(code) => code,
        Err(message) => {
            eprintln!("voocat: {message}");
            #[cfg(windows)]
            if gui_launch {
                show_win_dialog("VooCat 启动失败", &message, true);
            }
            2
        }
    };
    std::process::exit(code);
}

#[cfg(windows)]
fn is_std_handle_redirected(handle_id: u32) -> bool {
    use core::ffi::c_void;
    const FILE_TYPE_UNKNOWN: u32 = 0;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> *mut c_void;
        fn GetFileType(h_file: *mut c_void) -> u32;
    }

    // SAFETY: 仅查询当前进程标准句柄的类型，不解引用返回的句柄指针。
    unsafe {
        let handle = GetStdHandle(handle_id);
        !handle.is_null() && handle as isize != -1 && GetFileType(handle) != FILE_TYPE_UNKNOWN
    }
}

/// 命令行显式传参且标准输出/错误未被重定向到管道或文件时，回挂父控制台以便终端可见输出。
#[cfg(windows)]
fn attach_parent_console_if_needed() {
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;
    const STD_ERROR_HANDLE: u32 = (-12i32) as u32;

    if is_std_handle_redirected(STD_OUTPUT_HANDLE) || is_std_handle_redirected(STD_ERROR_HANDLE) {
        return;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
    }

    // SAFETY: 仅在无重定向的 CLI 模式下尝试附着父控制台；不存在父控制台时忽略返回值。
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Windows 无控制台双击启动时的原生提示或错误弹窗。
#[cfg(windows)]
fn show_win_dialog(title: &str, body: &str, is_error: bool) {
    use core::ffi::c_void;
    const MB_OK: u32 = 0x0000_0000;
    const MB_ICONERROR: u32 = 0x0000_0010;
    const MB_ICONINFORMATION: u32 = 0x0000_0040;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            h_wnd: *mut c_void,
            lp_text: *const u16,
            lp_caption: *const u16,
            u_type: u32,
        ) -> i32;
    }

    let caption: Vec<u16> = title.encode_utf16().chain(core::iter::once(0)).collect();
    let text: Vec<u16> = body.encode_utf16().chain(core::iter::once(0)).collect();
    let flags = MB_OK
        | if is_error {
            MB_ICONERROR
        } else {
            MB_ICONINFORMATION
        };
    // SAFETY: `caption` 与 `text` 均为以 NUL 结尾的有效 UTF-16 切片，并在弹窗返回前保持存活。
    unsafe {
        let _ = MessageBoxW(
            core::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            flags,
        );
    }
}
