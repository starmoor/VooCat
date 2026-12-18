//! `mod check --smoke` 离线冒烟测试引擎：在隔离沙箱中加载目标 mod 并依次触发常见 speech、signal 与定时器回调。
//! 所有回调在脱敏模拟快照与临时隔离目录内运行，绝不修改用户真实的 mods 目录或崩溃宿主。

use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::Instant,
};

use serde::Serialize;
use serde_json::{Value as Json, json};
use whisker_core::mind::{FlavorReason, Reason};
use whisker_mod::{HostFns, ModHost};

#[path = "mods_smoke/stage.rs"]
mod stage;
use stage::{mock_state, stage_mod_dir};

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

/// 静态校验目标 mod 目录（规范化路径、`ModHost::check`、`look` 配色与 `sprites.toml` 真实 PNG 解码）。
pub(super) fn check_static(dir: &Path) -> Result<(PathBuf, Json), String> {
    let canonical = fs::canonicalize(dir).map_err(|e| format!("{} 找不到：{e}", dir.display()))?;
    let report = ModHost::check(&canonical)?;
    if let Some(look) = report.get("look").filter(|look| !look.is_null()) {
        whisker_render::cat::Look::orange()
            .with_overrides(look)
            .map_err(|error| error.to_string())?;
    }
    if let Some(spec) = whisker_mod::sprites::SpritePackSpec::load_optional(&canonical)? {
        for (key, strip) in &spec.strips {
            let bytes = whisker_mod::sprites::read_sprite_png(&canonical, &strip.file)
                .map_err(|e| format!("序列帧 {key}（{}）校验失败：{e}", strip.file))?;
            whisker_render::sprite_pack::SpriteStrip::from_png_strip(
                &bytes,
                strip.frames,
                (strip.anchor_x, strip.anchor_y),
            )
            .map_err(|e| format!("序列帧 {key}（{}）校验失败：{e}", strip.file))?;
        }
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

#[cfg(test)]
#[path = "mods_smoke/tests.rs"]
mod tests;
