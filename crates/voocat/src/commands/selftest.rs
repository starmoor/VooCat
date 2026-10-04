//! selftest：headless 自检，不建窗口。每项检查有名字、结果与细节，`--json` 给 AI 读。
//! 退出码 0 表示全过。SSH 会话里跑的就是它，所以不能依赖桌面可见。

use std::io;

use serde_json::{Value, json};
use whisker_core::{
    paths::AppDirs,
    time::{Clock, local_parts},
};

use crate::commands::default_platform;

struct Check {
    name: &'static str,
    ok: bool,
    detail: Value,
}

pub fn run(json: bool) -> io::Result<i32> {
    let platform = default_platform();
    let dirs = AppDirs::detect()?;
    let clock = Clock::new();

    let mut checks: Vec<Check> = Vec::new();

    let session = platform.session();
    checks.push(match &session {
        Ok(s) => Check {
            name: "session",
            ok: true,
            detail: json!({
                "id": s.id,
                "interactive": s.interactive,
                "elevated": s.elevated,
            }),
        },
        Err(e) => Check {
            name: "session",
            ok: false,
            detail: json!({ "error": e.to_string() }),
        },
    });

    let memory = platform.memory();
    checks.push(match &memory {
        Ok(m) => Check {
            name: "memory",
            ok: true,
            detail: json!({
                "working_set_bytes": m.working_set_bytes,
                "private_bytes": m.private_bytes,
            }),
        },
        Err(e) => Check {
            name: "memory",
            ok: false,
            detail: json!({ "error": e.to_string() }),
        },
    });

    let unix = clock.unix();
    let offset = platform.local_offset_secs(unix);
    let (day, tod) = local_parts(unix, offset);
    checks.push(Check {
        name: "clock",
        ok: true,
        detail: json!({
            "unix_ms": unix.0,
            "local_day": day.dashed(),
            "local_secs": tod.0,
            "offset_secs": offset,
        }),
    });

    let dirs_check = dirs.ensure().and_then(|()| {
        let probe = dirs
            .home
            .join(format!(".selftest-probe-{}", std::process::id()));
        std::fs::write(&probe, b"ok")?;
        let read_res = std::fs::read(&probe);
        let remove_res = std::fs::remove_file(&probe);
        let back = read_res?;
        remove_res?;
        if back == b"ok" {
            Ok(())
        } else {
            Err(io::Error::other("probe readback mismatch"))
        }
    });
    checks.push(match dirs_check {
        Ok(()) => Check {
            name: "dirs",
            ok: true,
            detail: json!({ "home": whisker_core::paths::display_path(&dirs.home) }),
        },
        Err(e) => Check {
            name: "dirs",
            ok: false,
            detail: json!({ "home": whisker_core::paths::display_path(&dirs.home), "error": e.to_string() }),
        },
    });

    let all_ok = checks.iter().all(|c| c.ok);
    if json {
        let list: Vec<Value> = checks
            .iter()
            .map(|c| json!({ "name": c.name, "ok": c.ok, "detail": c.detail }))
            .collect();
        let out = json!({
            "ok": all_ok,
            "version": crate::cli::VERSION,
            "target": target_triple(),
            "platform": platform.name(),
            "pid": std::process::id(),
            "checks": list,
        });
        // stdout 只输出这一行 JSON，方便上层直接解析。
        println!("{out}");
    } else {
        for c in &checks {
            let mark = if c.ok { "ok" } else { "FAIL" };
            println!("[{mark}] {:<8} {}", c.name, c.detail);
        }
        println!("voocat {} on {}", crate::cli::VERSION, platform.name());
    }
    Ok(if all_ok { 0 } else { 1 })
}

fn target_triple() -> &'static str {
    #[cfg(all(target_arch = "x86_64", target_os = "windows", target_env = "gnu"))]
    {
        "x86_64-pc-windows-gnu"
    }
    #[cfg(all(target_arch = "x86_64", target_os = "windows", target_env = "msvc"))]
    {
        "x86_64-pc-windows-msvc"
    }
    #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
    {
        "aarch64-apple-darwin"
    }
    #[cfg(not(any(
        all(target_arch = "x86_64", target_os = "windows"),
        all(target_arch = "aarch64", target_os = "macos")
    )))]
    {
        "other"
    }
}
