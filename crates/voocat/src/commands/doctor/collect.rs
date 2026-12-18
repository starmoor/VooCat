//! 只读脱敏排障快照的数据采集辅助：实例、设置、大模型配置、Mod 状态、数量统计与脱敏日志尾部。

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use whisker_core::paths::AppDirs;

use super::{
    DoctorCounts, DoctorInstance, DoctorLlm, DoctorMod, DoctorSettings,
    redact::{redact_base_url, redact_line},
};

pub(super) const TAIL_LIMIT: usize = 20;
const MAX_TAIL_BYTES: u64 = 128 * 1024;

pub(super) fn collect_instances(dirs: &AppDirs, instance: Option<&str>) -> Vec<DoctorInstance> {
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

pub(super) fn collect_settings(dirs: &AppDirs) -> DoctorSettings {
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

pub(super) fn collect_llm_with(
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

pub(super) fn collect_mods(dirs: &AppDirs) -> Vec<DoctorMod> {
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

pub(super) fn collect_counts(dirs: &AppDirs, instance: Option<&str>) -> DoctorCounts {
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

pub(super) fn collect_recent_log_tail(dirs: &AppDirs, instance: Option<&str>) -> Vec<String> {
    let log_dirs = candidate_log_dirs(dirs, instance);
    let Some(path) = latest_matching_file(&log_dirs, |n| {
        n.ends_with(".log") && !n.starts_with("crash-")
    }) else {
        return Vec::new();
    };
    read_tail_redacted(&path, TAIL_LIMIT)
}

pub(super) fn collect_latest_crash_tail(
    dirs: &AppDirs,
    instance: Option<&str>,
) -> Option<Vec<String>> {
    let log_dirs = candidate_log_dirs(dirs, instance);
    let path = latest_matching_file(&log_dirs, |n| {
        n.starts_with("crash-") && n.ends_with(".log")
    })?;
    Some(read_tail_redacted(&path, TAIL_LIMIT))
}
