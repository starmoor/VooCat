//! `mod check --smoke` 离线冒烟测试引擎：在隔离沙箱中加载目标 mod 并依次触发常见 speech、signal 与定时器回调。
//! 所有回调在脱敏模拟快照与临时隔离目录内运行，绝不修改用户真实的 mods 目录或崩溃宿主。

use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use serde_json::{Value as Json, json};
use whisker_core::mind::{FlavorReason, Reason};
use whisker_mod::{HostFns, ModHost};

const MAX_STAGE_FILES: usize = 512;
const MAX_STAGE_BYTES: u64 = 8 * 1024 * 1024;
const TIMER_PROBE_MS: &[u64] = &[60_000, 300_000, 1_800_000, 3_600_000, 86_400_000];

/// `mod check --smoke` 离线冒烟汇总报告（支持单行 JSON 与人类可读文本）。
#[derive(Debug, Clone, Serialize)]
pub struct SmokeReport {
    pub ok: bool,
    pub mod_id: String,
    pub elapsed_ms: u64,
    pub hooks_run: usize,
    pub intents_emitted: usize,
    pub failures: Vec<String>,
    pub disabled_during_smoke: bool,
}

struct TempStage {
    root: PathBuf,
}

impl Drop for TempStage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// 静态校验目标 mod 目录（规范化路径、`ModHost::check` 与 `look` 配色合法性）。
pub(super) fn check_static(dir: &Path) -> Result<(PathBuf, Json), String> {
    let canonical = fs::canonicalize(dir).map_err(|e| format!("{} 找不到：{e}", dir.display()))?;
    let report = ModHost::check(&canonical)?;
    if let Some(look) = report.get("look").filter(|look| !look.is_null()) {
        whisker_render::cat::Look::orange()
            .with_overrides(look)
            .map_err(|error| error.to_string())?;
    }
    Ok((canonical, report))
}

/// 对目标 mod 目录执行完整离线沙箱冒烟测试。
pub fn smoke_check_dir(dir: &Path) -> SmokeReport {
    let started = Instant::now();
    let fallback_id = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown")
        .to_string();

    let (canonical, static_report) = match check_static(dir) {
        Ok(ok) => ok,
        Err(err) => {
            return SmokeReport {
                ok: false,
                mod_id: fallback_id,
                elapsed_ms: elapsed_u64(&started),
                hooks_run: 0,
                intents_emitted: 0,
                failures: vec![err],
                disabled_during_smoke: false,
            };
        }
    };
    let mod_id = static_report["id"]
        .as_str()
        .unwrap_or(&fallback_id)
        .to_string();

    let stage = match stage_mod_dir(&canonical, &mod_id) {
        Ok(stage) => stage,
        Err(err) => {
            return SmokeReport {
                ok: false,
                mod_id,
                elapsed_ms: elapsed_u64(&started),
                hooks_run: 0,
                intents_emitted: 0,
                failures: vec![err],
                disabled_during_smoke: false,
            };
        }
    };

    let now_ms = Rc::new(Cell::new(0u64));
    let now_reader = Rc::clone(&now_ms);
    let host_fns = Rc::new(HostFns {
        state: Rc::new(mock_state),
        now_ms: Rc::new(move || now_reader.get()),
    });
    let (mut host, reports) = ModHost::load(&stage.root, host_fns);

    let mut failures: Vec<String> = reports
        .into_iter()
        .filter(|r| !r.ok)
        .map(|r| format!("{}：{}", r.id, r.message))
        .collect();
    drain_host_failures(&mut host, &mut failures);

    let loaded_active = host.active_count() > 0;
    let mut hooks_run = 0usize;
    let mut intents_emitted = 0usize;

    if loaded_active {
        for flavor in FlavorReason::ALL {
            let reason = Reason::Flavor(flavor);
            let detail = json!({
                "day_phase": "afternoon",
                "focus_category": "coding",
                "work_minutes": 45,
                "surface": "ground",
                "pomodoro_phase": "focus",
            });
            let outcome = host.on_speech(reason.key(), "喵~", detail);
            hooks_run += 1;
            intents_emitted += outcome.intents.len();
            drain_host_failures(&mut host, &mut failures);
        }

        let base_speeches = [
            ("petted", json!({"action": "pet", "day_phase": "morning"})),
            ("morning", json!({"day_phase": "morning"})),
            ("water", json!({"day_phase": "afternoon"})),
            ("returned", json!({"minutes": 45, "day_phase": "afternoon"})),
            (
                "work_streak",
                json!({"minutes": 60, "day_phase": "afternoon"}),
            ),
            ("reminder", json!({"id": "r1", "day_phase": "afternoon"})),
            ("hungry", json!({"day_phase": "evening"})),
            ("thirsty", json!({"day_phase": "evening"})),
        ];
        for (reason, detail) in base_speeches {
            let outcome = host.on_speech(reason, "喵~", detail);
            hooks_run += 1;
            intents_emitted += outcome.intents.len();
            drain_host_failures(&mut host, &mut failures);
        }

        let signals = [
            ("presence", json!({"from": "idle", "to": "active"})),
            ("returned", json!({"minutes": 30})),
            ("focus", json!({"from": "browser", "to": "coding"})),
            ("work_streak", json!({"minutes": 50})),
            ("resumed", json!({"minutes": 15})),
            ("booted", json!({})),
            ("session", json!({"event": "unlock"})),
        ];
        for (name, detail) in signals {
            let intents = host.on_signal(name, detail);
            hooks_run += 1;
            intents_emitted += intents.len();
            drain_host_failures(&mut host, &mut failures);
        }

        for &tick_ms in TIMER_PROBE_MS {
            now_ms.set(tick_ms);
            let due = host.timers_due(tick_ms);
            hooks_run += 1;
            for (_, intents) in due {
                intents_emitted += intents.len();
            }
            drain_host_failures(&mut host, &mut failures);
        }
    }

    let disabled_during_smoke = loaded_active && host.active_count() == 0;
    let ok = loaded_active && failures.is_empty() && !disabled_during_smoke;
    SmokeReport {
        ok,
        mod_id,
        elapsed_ms: elapsed_u64(&started),
        hooks_run,
        intents_emitted,
        failures,
        disabled_during_smoke,
    }
}

/// 执行 `mod check`（支持 `--smoke` 离线冒烟与 `--json` 单行输出）。
pub fn run_check_with_smoke(dir: &Path, json: bool, smoke: bool) -> Result<i32, String> {
    if !smoke {
        return match check_static(dir) {
            Ok((_, report)) => {
                if json {
                    println!("{report}");
                } else {
                    println!("{}", super::describe_check(&report));
                }
                Ok(0)
            }
            Err(message) => {
                if json {
                    println!("{}", json!({"ok": false, "error": message}));
                    Ok(1)
                } else {
                    Err(message)
                }
            }
        };
    }

    let report = smoke_check_dir(dir);
    if json {
        let line =
            serde_json::to_string(&report).map_err(|e| format!("序列化冒烟报告失败：{e}"))?;
        println!("{line}");
    } else {
        println!("{}", format_smoke_report(&report));
    }
    Ok(if report.ok { 0 } else { 1 })
}

/// 将 `SmokeReport` 格式化为人类可读摘要。
pub(super) fn format_smoke_report(report: &SmokeReport) -> String {
    let status = if report.ok { "通过" } else { "失败" };
    let mut lines = vec![format!(
        "{} 离线冒烟{status}（耗时 {} ms，触发 {} 次，意图 {} 条{}）",
        report.mod_id,
        report.elapsed_ms,
        report.hooks_run,
        report.intents_emitted,
        if report.disabled_during_smoke {
            "，冒烟期间触发熔断停用"
        } else {
            ""
        }
    )];
    for failure in &report.failures {
        lines.push(format!("  失败：{failure}"));
    }
    lines.join("\n")
}

fn drain_host_failures(host: &mut ModHost, out: &mut Vec<String>) {
    for err in host.take_failures() {
        out.push(err.to_string());
    }
}

fn elapsed_u64(started: &Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn mock_state() -> Json {
    json!({
        "presence": "active",
        "behavior": "发呆",
        "behavior_key": "idle",
        "local_time": "14:30",
        "day_phase": "afternoon",
        "needs": {
            "hunger": 30.0,
            "thirst": 25.0,
            "fatigue": 20.0,
            "weight": 40.0,
            "happiness": 80.0,
        },
        "affect": {
            "joy": 0.6,
            "fear": 0.0,
            "anger": 0.0,
        },
        "profile": {
            "breed": "orange_tabby",
            "age_months": 18.0,
            "effective_lively": 65.0,
        },
        "surface": "ground",
        "do_not_disturb": false,
        "pomodoro": {
            "phase": "focus",
            "paused": false,
            "quiet_focus": false,
        },
        "mood": "calm",
        "focus": {
            "app": "editor",
            "category": "coding",
        },
        "work_minutes": 45,
    })
}

static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

fn stage_mod_dir(src: &Path, mod_id: &str) -> Result<TempStage, String> {
    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let root = std::env::temp_dir().join(format!(
        "voocat-mod-smoke-{}-{seq}-{nanos}",
        std::process::id()
    ));
    let dst = root.join(mod_id);
    fs::create_dir_all(&dst).map_err(|e| format!("创建冒烟临时目录失败：{e}"))?;
    let stage = TempStage { root };
    let mut files = 0usize;
    let mut bytes = 0u64;
    copy_dir_bounded(src, &dst, &mut files, &mut bytes)?;
    Ok(stage)
}

fn copy_dir_bounded(
    src: &Path,
    dst: &Path,
    files: &mut usize,
    bytes: &mut u64,
) -> Result<(), String> {
    let entries = fs::read_dir(src).map_err(|e| format!("读取 {} 失败：{e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("遍历 {} 失败：{e}", src.display()))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("读取 {} 元数据失败：{e}", path.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let target = dst.join(entry.file_name());
        if meta.file_type().is_dir() {
            fs::create_dir_all(&target)
                .map_err(|e| format!("创建 {} 失败：{e}", target.display()))?;
            copy_dir_bounded(&path, &target, files, bytes)?;
        } else if meta.file_type().is_file() {
            *files += 1;
            if *files > MAX_STAGE_FILES {
                return Err(format!("mod 文件数超过冒烟隔离上限 {MAX_STAGE_FILES}"));
            }
            *bytes = bytes.saturating_add(meta.len());
            if *bytes > MAX_STAGE_BYTES {
                return Err("mod 总大小超过冒烟隔离上限 8 MiB".into());
            }
            fs::copy(&path, &target).map_err(|e| format!("复制 {} 失败：{e}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_test_mod(tag: &str, id: &str, permissions: &str, script: &str) -> (PathBuf, PathBuf) {
        let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "voocat-smoke-ut-{tag}-{}-{seq}-{nanos}",
            std::process::id()
        ));
        let dir = root.join(id);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&dir).unwrap();
        let manifest = format!(
            "id = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\npermissions = [{permissions}]\n\
             [budget]\ninstructions = 50000\nmemory_mb = 2\n"
        );
        fs::write(dir.join("mod.toml"), manifest).unwrap();
        fs::write(dir.join("init.lua"), script).unwrap();
        (root, dir)
    }

    #[test]
    fn smoke_passes_for_default_lines_style_valid_mod() {
        let script = r#"
local lines = {
    sneeze = "阿嚏！",
    yawn = "哈欠~",
    petted = "咕噜咕噜~",
}
voocat.on("speech", function(info)
    local st = voocat.state()
    if st.presence == "active" and lines[info.reason] then
        return lines[info.reason]
    end
end)
voocat.on("signal", function(sig)
    if sig.name == "returned" then
        voocat.say("欢迎回来！")
    end
end)
voocat.every(5, function()
    local st = voocat.state()
    if st.work_minutes >= 30 then
        voocat.say("歇一歇吧~")
    end
end)
"#;
        let (root, dir) = write_test_mod("valid", "valid-lines", "\"speak\", \"state\"", script);
        let report = smoke_check_dir(&dir);
        assert!(report.ok, "{report:?}");
        assert_eq!(report.mod_id, "valid-lines");
        assert!(report.failures.is_empty(), "{report:?}");
        assert!(!report.disabled_during_smoke);
        assert!(report.hooks_run >= FlavorReason::ALL.len() + 8 + 7 + TIMER_PROBE_MS.len());
        assert!(report.intents_emitted >= 2, "{report:?}");
        let json = serde_json::to_string(&report).unwrap();
        assert!(!json.contains('\n'));
        assert!(format_smoke_report(&report).contains("离线冒烟通过"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn smoke_catches_throwing_unauthorized_and_infinite_loop_mods_without_crashing() {
        // 1. 回调持续抛错：应记录失败并触发连续出错停用熔断。
        let (root_err, dir_err) = write_test_mod(
            "throw",
            "bad-throw",
            "\"speak\"",
            "voocat.on(\"speech\", function(_) error(\"boom-callback\") end)",
        );
        let rep_err = smoke_check_dir(&dir_err);
        assert!(!rep_err.ok, "{rep_err:?}");
        assert!(!rep_err.failures.is_empty(), "{rep_err:?}");
        assert!(rep_err.disabled_during_smoke, "{rep_err:?}");
        assert!(rep_err.failures.iter().any(|f| f.contains("boom-callback")));
        let _ = fs::remove_dir_all(&root_err);

        // 2. 越权调用（未声明 act 权限却调用 voocat.act）：应被沙箱拦截。
        let (root_perm, dir_perm) = write_test_mod(
            "perm",
            "bad-perm",
            "\"state\"",
            "voocat.on(\"signal\", function(_) voocat.act(\"stretch\") end)",
        );
        let rep_perm = smoke_check_dir(&dir_perm);
        assert!(!rep_perm.ok, "{rep_perm:?}");
        assert!(
            rep_perm.failures.iter().any(|f| f.contains("越权")),
            "{rep_perm:?}"
        );
        let _ = fs::remove_dir_all(&root_perm);

        // 3. 死循环超时：应被指令预算拦截，不崩溃宿主。
        let (root_loop, dir_loop) = write_test_mod(
            "loop",
            "bad-loop",
            "\"speak\"",
            "voocat.on(\"speech\", function(_) while true do end end)",
        );
        let rep_loop = smoke_check_dir(&dir_loop);
        assert!(!rep_loop.ok, "{rep_loop:?}");
        assert!(!rep_loop.failures.is_empty(), "{rep_loop:?}");
        assert!(rep_loop.disabled_during_smoke, "{rep_loop:?}");
        let _ = fs::remove_dir_all(&root_loop);
    }
}
