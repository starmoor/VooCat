//! 只读脱敏排障快照引擎：汇总版本、实例、设置摘要、大模型配置状态、mod 列表、数量统计与脱敏日志尾部。
//! 严禁输出任何明文 API 密钥、Bearer token、用户绝对路径、记忆原文或提醒正文。

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use serde::Serialize;
use whisker_core::paths::AppDirs;

mod redact;
use redact::{redact_base_url, redact_line};

const TAIL_LIMIT: usize = 20;
const MAX_TAIL_BYTES: u64 = 128 * 1024;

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

fn collect_instances(dirs: &AppDirs, instance: Option<&str>) -> Vec<DoctorInstance> {
    let mut items: Vec<DoctorInstance> = crate::instances::list_instances(dirs, instance)
        .into_iter()
        .map(|it| DoctorInstance {
            id: redact_line(&it.id),
            running: it.running,
        })
        .collect();
    if let Some(target) = instance {
        items.retain(|it| it.id == target);
    }
    items
}

fn collect_settings(dirs: &AppDirs) -> DoctorSettings {
    let s = crate::settings::load(dirs).unwrap_or_default();
    DoctorSettings {
        volume: s.volume,
        muted: s.muted,
        wander: format!("{:?}", s.wander).to_ascii_lowercase(),
        window_terrain: s.window_terrain,
        do_not_disturb: s.do_not_disturb,
        gaze_mode: format!("{:?}", s.gaze_mode).to_ascii_lowercase(),
    }
}

fn collect_llm_with(
    dirs: &AppDirs,
    has_key: impl FnOnce(&crate::llm_config::LlmConfig) -> bool,
) -> DoctorLlm {
    let Ok(raw) = crate::llm_config::load_raw(dirs) else {
        return DoctorLlm {
            configured: false,
            enabled: false,
            provider: None,
            model: None,
            base_url: None,
        };
    };
    let configured = has_key(&raw);
    let enabled = raw.enabled.unwrap_or(true);
    let provider = {
        let p = raw.provider.trim();
        (!p.is_empty()).then(|| redact_line(p))
    };
    let model = raw
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(redact_line);
    let base_url = raw.base_url.as_deref().and_then(redact_base_url);
    DoctorLlm {
        configured,
        enabled,
        provider,
        model,
        base_url,
    }
}

fn collect_mods(dirs: &AppDirs) -> Vec<DoctorMod> {
    let mut states: BTreeMap<String, &'static str> = BTreeMap::new();
    let mut disabled_ids: BTreeSet<String> = BTreeSet::new();
    if let Ok(entries) = fs::read_dir(dirs.mods_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || name == "__MACOSX" {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if let Some(id) = name.strip_suffix(whisker_mod::DISABLED_SUFFIX) {
                if !id.is_empty() {
                    disabled_ids.insert(id.to_string());
                }
            } else if meta.file_type().is_dir() {
                states.insert(name.to_string(), "enabled");
            }
        }
    }
    for bundled in crate::builtin::all() {
        states.entry(bundled.id.to_string()).or_insert("enabled");
    }
    for id in disabled_ids {
        states.insert(id, "disabled");
    }
    states
        .into_iter()
        .map(|(id, status)| DoctorMod {
            id: redact_line(&id),
            status,
        })
        .collect()
}

fn collect_counts(dirs: &AppDirs, instance: Option<&str>) -> DoctorCounts {
    DoctorCounts {
        reminders: crate::reminders::load(&dirs.config_dir().join("reminders.json"))
            .map_or(0, |v| v.len()),
        memory_notes: count_memory_notes(dirs, instance),
        usage_log_days: count_usage_log_days(&dirs.shared_dir()),
    }
}

fn count_memory_notes(dirs: &AppDirs, instance: Option<&str>) -> usize {
    if let Some(id) = instance {
        return crate::profile::load(&dirs.instance_dir(id).join("profile.json"))
            .ok()
            .flatten()
            .map_or(0, |p| p.memory.len());
    }
    let Ok(entries) = fs::read_dir(dirs.instances_dir()) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| {
            crate::profile::load(&e.path().join("profile.json"))
                .ok()
                .flatten()
                .map_or(0, |p| p.memory.len())
        })
        .sum()
}

fn count_usage_log_days(shared_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(shared_dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_file())
                && e.file_name().to_str().is_some_and(|n| {
                    n.starts_with("usage-") && n.ends_with(".jsonl") && n.len() == 22
                })
        })
        .count()
}

fn candidate_log_dirs(dirs: &AppDirs, instance: Option<&str>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(id) = instance {
        out.push(dirs.instance_logs_dir(id));
    } else if let Ok(entries) = fs::read_dir(dirs.instances_dir()) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .collect();
        names.sort();
        for id in names {
            out.push(dirs.instance_logs_dir(&id));
        }
    }
    out.push(dirs.home.join("logs"));
    out
}

fn latest_matching_file(dirs: &[PathBuf], predicate: impl Fn(&str) -> bool) -> Option<PathBuf> {
    let mut candidates: Vec<(String, PathBuf)> = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if predicate(&name) {
                candidates.push((name, entry.path()));
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    candidates.into_iter().next().map(|(_, path)| path)
}

fn read_tail_redacted(path: &Path, limit: usize) -> Vec<String> {
    let Ok(mut file) = fs::File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map_or(0, |m| m.len());
    let start = len.saturating_sub(MAX_TAIL_BYTES);
    if start > 0 && file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&buf);
    let all: Vec<&str> = text.lines().collect();
    let skip = all.len().saturating_sub(limit);
    all[skip..].iter().map(|line| redact_line(line)).collect()
}

fn collect_recent_log_tail(dirs: &AppDirs, instance: Option<&str>) -> Vec<String> {
    let log_dirs = candidate_log_dirs(dirs, instance);
    let Some(path) = latest_matching_file(&log_dirs, |n| {
        n.ends_with(".log") && !n.starts_with("crash-")
    }) else {
        return Vec::new();
    };
    read_tail_redacted(&path, TAIL_LIMIT)
}

fn collect_latest_crash_tail(dirs: &AppDirs, instance: Option<&str>) -> Option<Vec<String>> {
    let log_dirs = candidate_log_dirs(dirs, instance);
    let path = latest_matching_file(&log_dirs, |n| {
        n.starts_with("crash-") && n.ends_with(".log")
    })?;
    Some(read_tail_redacted(&path, TAIL_LIMIT))
}

#[cfg(test)]
mod tests;
