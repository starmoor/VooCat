//! 调试窗口 CLI 快捷命令标签映射、外部子命令参数构造与子进程执行辅助。

use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

use whisker_core::paths::{AppDirs, is_safe_id};
use whisker_platform::debug::DebugCliCommand;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub(super) fn label_of(cmd: &DebugCliCommand) -> &'static str {
    match cmd {
        DebugCliCommand::Doctor => "doctor",
        DebugCliCommand::UsageSummary => "usage --summary",
        DebugCliCommand::UsageTokens => "usage --tokens",
        DebugCliCommand::DumpTerrain => "dump-terrain",
        DebugCliCommand::DumpTerrainSvg => "dump-terrain --svg",
        DebugCliCommand::SimSay { .. } => "sim-say",
        DebugCliCommand::SimOnboardReplay => "sim-onboard --replay",
        DebugCliCommand::SimMicro { .. } => "sim-micro",
        DebugCliCommand::ModReload => "mod reload",
        DebugCliCommand::InstanceStart { .. } => "instance start",
        DebugCliCommand::InstanceStop { .. } => "instance stop",
        DebugCliCommand::LlmPing => "llm ping",
        DebugCliCommand::Replay { .. } => "replay",
    }
}

/// 构造后台子命令参数列表（仅用于外部/IO 命令，返回 `Err` 表示参数校验失败）。
pub(in crate::runtime::driver::debug) fn build_cli_args(
    cmd: &DebugCliCommand,
    current_id: &str,
) -> Result<Vec<String>, String> {
    match cmd {
        DebugCliCommand::Doctor => Ok(vec!["doctor".into(), "--id".into(), current_id.into()]),
        DebugCliCommand::UsageSummary => Ok(vec!["usage".into(), "--summary".into()]),
        DebugCliCommand::UsageTokens => Ok(vec!["usage".into(), "--tokens".into()]),
        DebugCliCommand::InstanceStart { id } => {
            let trimmed = id.trim();
            if trimmed.is_empty() {
                Ok(vec!["instance".into(), "start".into()])
            } else if is_safe_id(trimmed) {
                Ok(vec![
                    "instance".into(),
                    "start".into(),
                    "--id".into(),
                    trimmed.into(),
                ])
            } else {
                Err(format!("实例 ID 不合法：{trimmed}"))
            }
        }
        DebugCliCommand::InstanceStop { id } => {
            let trimmed = id.trim();
            let target = if trimmed.is_empty() {
                current_id
            } else {
                trimmed
            };
            if !is_safe_id(target) {
                return Err(format!("实例 ID 不合法：{target}"));
            }
            Ok(vec![
                "instance".into(),
                "stop".into(),
                "--id".into(),
                target.into(),
            ])
        }
        DebugCliCommand::LlmPing => Ok(vec!["llm".into(), "ping".into()]),
        DebugCliCommand::Replay { path } => {
            let trimmed = path.trim();
            if trimmed.is_empty() {
                return Err("请先填写 .ndjson 录制文件路径再执行 replay".into());
            }
            if trimmed.starts_with('-') {
                return Err("replay 文件路径不能以 - 开头".into());
            }
            Ok(vec!["replay".into(), trimmed.into()])
        }
        _ => Err(format!("内部错误：{} 应走内存态直调", label_of(cmd))),
    }
}

pub(super) fn run_current_exe(args: &[String], dirs: &AppDirs) -> Result<String, String> {
    run_current_exe_with_stdin(args, dirs, None)
}

pub(super) fn run_current_exe_with_stdin(
    args: &[String],
    dirs: &AppDirs,
    stdin_input: Option<(&Path, &str)>,
) -> Result<String, String> {
    if let Some((ensure_dir, _)) = stdin_input {
        std::fs::create_dir_all(ensure_dir).map_err(|e| format!("创建输出目录失败：{e}"))?;
    }
    let exe = std::env::current_exe().map_err(|e| format!("无法定位当前程序：{e}"))?;
    let mut proc_cmd = Command::new(exe);
    proc_cmd.args(args).env("VOOCAT_HOME", &dirs.home);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        proc_cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut stdin_err = None;
    let out = if let Some((_, payload)) = stdin_input {
        proc_cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = proc_cmd
            .spawn()
            .map_err(|e| format!("启动子命令失败：{e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin_err = stdin.write_all(payload.as_bytes()).err();
        }
        child
            .wait_with_output()
            .map_err(|e| format!("等待子命令失败：{e}"))?
    } else {
        proc_cmd
            .output()
            .map_err(|e| format!("启动子命令失败：{e}"))?
    };
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let combined = match (stdout.is_empty(), stderr.is_empty()) {
        (false, false) => format!("{stdout}\n{stderr}"),
        (false, true) => stdout,
        (true, false) => stderr,
        (true, true) => String::new(),
    };
    if out.status.success() {
        if let Some(err) = stdin_err {
            return Err(format!("发送标准输入失败：{err}"));
        }
        Ok(if combined.is_empty() {
            "完成（无输出）".to_string()
        } else {
            combined
        })
    } else {
        let code = out
            .status
            .code()
            .map_or_else(|| "已中断".to_string(), |c| format!("退出码 {c}"));
        Err(if combined.is_empty() {
            code
        } else {
            format!("{code}：{combined}")
        })
    }
}

pub(super) fn format_svg_result(
    res: Result<String, String>,
    display_out: &str,
) -> Result<String, String> {
    res.map(|text| {
        if text.contains(display_out) {
            text
        } else if text == "完成（无输出）" {
            format!("已保存：{display_out}")
        } else {
            format!("已保存：{display_out}\n{text}")
        }
    })
}
