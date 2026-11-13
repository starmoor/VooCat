//! 确定性事件录制格式与离线回放引擎，全部序列化 DTO 驻留 `voocat` 以守住内核零依赖。
//! 子模块导航：脱敏 NDJSON 录制格式与示例写出 `dto`、离线回放与不变量校验 `runner`。

pub mod dto;
pub mod runner;
#[cfg(test)]
mod tests;

use std::{
    io::{self, BufReader},
    path::Path,
};

use serde_json::json;

use crate::cli::Opts;

/// `voocat replay` 命令行入口：支持 `--sample <out.ndjson>` 生成脱敏示例，或回放指定文件 / stdin（`-`）。
pub fn cli_run(positional_file: Option<&str>, opts: &Opts, json: bool) -> io::Result<i32> {
    let sample = opts.get("sample");
    let steps = opts.number::<usize>("steps").map_err(crate::cli::usage)?;
    let no_check = opts.has("no-check");

    if let Some(out) = sample {
        if positional_file.is_some() || steps.is_some() || no_check {
            return Err(crate::cli::usage(
                "--sample 不能与输入文件、--steps 或 --no-check 同时使用".into(),
            ));
        }
        if out.trim().is_empty() {
            return Err(crate::cli::usage("--sample 输出路径不能为空".into()));
        }
        let events = dto::write_sample_ndjson(Path::new(out))?;
        if json {
            println!("{}", json!({"ok": true, "path": out, "events": events}));
        } else {
            println!("已生成脱敏示例录制文件：{out}（共 {events} 条事件）");
        }
        return Ok(0);
    }

    let Some(path) = positional_file else {
        return Err(crate::cli::usage(
            "用法：voocat replay <file.ndjson|-> [--steps N] [--no-check] | --sample <out.ndjson>"
                .into(),
        ));
    };
    if path.trim().is_empty() {
        return Err(crate::cli::usage("输入文件路径不能为空".into()));
    }
    let replay_opts = runner::ReplayOptions {
        max_steps: steps,
        check_invariants: !no_check,
    };
    let report = if path == "-" {
        let stdin = io::stdin();
        runner::run_replay_reader(BufReader::new(stdin.lock()), replay_opts)
    } else {
        runner::run_replay(Path::new(path), replay_opts)
    }
    .map_err(io::Error::other)?;

    if json {
        println!(
            "{}",
            serde_json::to_string(&report).map_err(|e| io::Error::other(e.to_string()))?
        );
    } else {
        println!(
            "回放完成：处理 {} 条事件，产出 {} 条效果，最终位置 ({}, {})，行为 {}，发言 {} 次，番茄钟 {}，违规 {} 项",
            report.events_processed,
            report.effects_emitted,
            report.final_pos[0],
            report.final_pos[1],
            report.final_behavior,
            report.speech_count,
            report.pomodoro_phase,
            report.violations.len(),
        );
        for v in &report.violations {
            eprintln!("  [违规] {v}");
        }
    }
    Ok(if report.ok { 0 } else { 1 })
}
