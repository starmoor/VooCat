//! 只读脱敏排障快照引擎：汇总版本、实例、设置摘要、大模型配置状态、mod 列表、数量统计与脱敏日志尾部。
//! 严禁输出任何明文 API 密钥、Bearer token、用户绝对路径、记忆原文或提醒正文。
//! 子模块导航：采集逻辑见 `collect`，脱敏规则见 `redact`，单测见 `tests`。

use std::{fs, path::Path};

use serde::Serialize;
use whisker_core::paths::AppDirs;

mod collect;
mod redact;
#[cfg(test)]
use collect::TAIL_LIMIT;
use collect::{
    collect_counts, collect_instances, collect_latest_crash_tail, collect_llm_with, collect_mods,
    collect_recent_log_tail, collect_settings,
};
#[cfg(test)]
use std::path::PathBuf;

/// 排障快照总览（支持单行 JSON 与人类可读摘要）。
#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub version: String,
    pub os: String,
    pub arch: String,
    pub instances: Vec<DoctorInstance>,
    pub settings: DoctorSettings,
    pub llm: DoctorLlm,
    pub mods: Vec<DoctorMod>,
    pub counts: DoctorCounts,
    pub recent_log_tail: Vec<String>,
    pub latest_crash_tail: Option<Vec<String>>,
}

/// 实例脱敏摘要（仅 id 与运行态，不含路径）。
#[derive(Debug, Clone, Serialize)]
pub struct DoctorInstance {
    pub id: String,
    pub running: bool,
}

/// 设置脱敏摘要（仅关键开关与非敏感字段）。
#[derive(Debug, Clone, Serialize)]
pub struct DoctorSettings {
    pub volume: u8,
    pub muted: bool,
    pub wander: String,
    pub window_terrain: bool,
    pub do_not_disturb: bool,
    pub gaze_mode: String,
}

/// 大模型脱敏状态（不含密钥字段）。
#[derive(Debug, Clone, Serialize)]
pub struct DoctorLlm {
    pub configured: bool,
    pub enabled: bool,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub base_url: Option<String>,
}

/// Mod 启用/停用摘要（仅 id 与状态）。
#[derive(Debug, Clone, Serialize)]
pub struct DoctorMod {
    pub id: String,
    pub status: &'static str,
}

/// 数量统计（不输出提醒正文或记忆原文）。
#[derive(Debug, Clone, Serialize)]
pub struct DoctorCounts {
    pub reminders: usize,
    pub memory_notes: usize,
    pub usage_log_days: usize,
}

/// 采集只读脱敏排障快照；缺文件或空目录时安全降级、绝不 panic。
pub fn collect_doctor_report(dirs: &AppDirs, instance: Option<&str>) -> DoctorReport {
    collect_doctor_report_with(dirs, instance, crate::llm_config::has_configured_key)
}

fn collect_doctor_report_with(
    dirs: &AppDirs,
    instance: Option<&str>,
    has_key: impl FnOnce(&crate::llm_config::LlmConfig) -> bool,
) -> DoctorReport {
    DoctorReport {
        version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        instances: collect_instances(dirs, instance),
        settings: collect_settings(dirs),
        llm: collect_llm_with(dirs, has_key),
        mods: collect_mods(dirs),
        counts: collect_counts(dirs, instance),
        recent_log_tail: collect_recent_log_tail(dirs, instance),
        latest_crash_tail: collect_latest_crash_tail(dirs, instance),
    }
}

/// 执行 `doctor` 诊断导出：支持 `--json` 单行输出与 `--out <路径>` 原子写入（`-` 写 stdout）。
pub fn run(json: bool, instance: Option<&str>, out: Option<&str>) -> Result<i32, String> {
    let dirs = AppDirs::detect().map_err(|e| format!("无法定位数据目录：{e}"))?;
    let report = collect_doctor_report(&dirs, instance);
    let rendered = render_report(&report, json)?;
    write_output(&rendered, out)?;
    Ok(0)
}

fn render_report(report: &DoctorReport, json: bool) -> Result<String, String> {
    if json {
        serde_json::to_string(report).map_err(|e| format!("序列化诊断快照失败：{e}"))
    } else {
        Ok(format_human(report))
    }
}

fn write_output(content: &str, out: Option<&str>) -> Result<(), String> {
    match out.map(str::trim).filter(|p| !p.is_empty()) {
        None | Some("-") => {
            println!("{content}");
            Ok(())
        }
        Some(target) => {
            let path = Path::new(target);
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("无法创建输出目录 {}：{e}", parent.display()))?;
            }
            let payload = format!("{content}\n");
            crate::settings::atomic_write(path, payload.as_bytes())
                .map_err(|e| format!("写出诊断快照失败：{e}"))?;
            Ok(())
        }
    }
}

fn format_human(r: &DoctorReport) -> String {
    let mut lines = vec![format!(
        "VooCat Doctor v{} ({}/{})",
        r.version, r.os, r.arch
    )];
    let inst_desc = if r.instances.is_empty() {
        "无".to_string()
    } else {
        r.instances
            .iter()
            .map(|it| {
                format!(
                    "{}({})",
                    it.id,
                    if it.running { "运行中" } else { "未运行" }
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    lines.push(format!("实例: {inst_desc}"));
    lines.push(format!(
        "设置: 音量={} 静音={} 散步={} 窗顶地形={} 免打扰={} 眼神={}",
        r.settings.volume,
        r.settings.muted,
        r.settings.wander,
        r.settings.window_terrain,
        r.settings.do_not_disturb,
        r.settings.gaze_mode
    ));
    lines.push(format!(
        "大模型: 已配置={} 启用={} 服务商={} 模型={} 地址={}",
        r.llm.configured,
        r.llm.enabled,
        r.llm.provider.as_deref().unwrap_or("-"),
        r.llm.model.as_deref().unwrap_or("-"),
        r.llm.base_url.as_deref().unwrap_or("-")
    ));
    let mod_desc = if r.mods.is_empty() {
        "无".to_string()
    } else {
        r.mods
            .iter()
            .map(|m| format!("{}({})", m.id, m.status))
            .collect::<Vec<_>>()
            .join(", ")
    };
    lines.push(format!("Mod: {mod_desc}"));
    lines.push(format!(
        "统计: 提醒={} 记忆={} 使用日志天数={}",
        r.counts.reminders, r.counts.memory_notes, r.counts.usage_log_days
    ));
    lines.push(format!("最近日志: {} 行", r.recent_log_tail.len()));
    for line in &r.recent_log_tail {
        lines.push(format!("  {line}"));
    }
    match &r.latest_crash_tail {
        Some(crash) => {
            lines.push(format!("最近崩溃报告: {} 行", crash.len()));
            for line in crash {
                lines.push(format!("  {line}"));
            }
        }
        None => lines.push("最近崩溃报告: 无".to_string()),
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests;
