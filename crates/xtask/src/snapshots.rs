//! 渲染视觉回归快照：批量调用 `voocat render` 生成代表性姿态帧，与基线 PNG 逐像素对比并输出差异掩码。
//! 子模块导航：纯标准库 PNG 编解码 `png`、逐像素差异统计与掩码生成 `diff`、快照用例清单 `cases`。

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use super::{repo_root, to_slash};

mod cases;
mod diff;
mod png;
#[cfg(test)]
mod tests;

use cases::{CASES, SnapshotCase};
use diff::{DiffConfig, compare_rgba};

#[derive(Debug, Clone, Default, PartialEq)]
struct SnapshotArgs {
    update: bool,
    only: Option<String>,
    diff: DiffConfig,
    baseline_dir: Option<PathBuf>,
    diff_dir: Option<PathBuf>,
}

pub(super) fn run(args: &[String]) -> i32 {
    let parsed = match parse_args(args) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("snapshots: {msg}");
            eprintln!(
                "usage: cargo run -p xtask -- snapshots [--update] [--only <substr>] [--max-channel-diff <0..255>] [--max-ratio <0..1>] [--baseline-dir <dir>] [--diff-dir <dir>]"
            );
            return 2;
        }
    };
    let root = repo_root();
    let baseline_dir = parsed
        .baseline_dir
        .unwrap_or_else(|| root.join("tests/snapshots"));
    let diff_dir = parsed
        .diff_dir
        .unwrap_or_else(|| target_dir(&root).join("snapshots-diff"));

    let selected: Vec<&SnapshotCase> = CASES
        .iter()
        .filter(|c| {
            parsed
                .only
                .as_deref()
                .is_none_or(|pat| c.name.contains(pat))
        })
        .collect();
    if selected.is_empty() {
        eprintln!(
            "snapshots: 未匹配到任何用例（--only {:?}）",
            parsed.only.as_deref().unwrap_or("")
        );
        return 2;
    }

    let voocat_bin = match ensure_voocat_binary(&root) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("snapshots: {msg}");
            return 1;
        }
    };

    if parsed.update {
        run_update(&voocat_bin, &baseline_dir, &selected)
    } else {
        run_compare(
            &root,
            &voocat_bin,
            &baseline_dir,
            &diff_dir,
            &selected,
            parsed.diff,
        )
    }
}

fn parse_args(args: &[String]) -> Result<SnapshotArgs, String> {
    let mut out = SnapshotArgs::default();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--update" => {
                out.update = true;
                i += 1;
            }
            "--only" => {
                let val = next_val(args, i, "--only")?;
                if val.is_empty() {
                    return Err("--only 不能为空".into());
                }
                out.only = Some(val.to_string());
                i += 2;
            }
            "--max-channel-diff" => {
                let raw = next_val(args, i, "--max-channel-diff")?;
                out.diff.max_channel_diff = raw
                    .parse::<u8>()
                    .map_err(|_| format!("--max-channel-diff 应为 0..=255 的整数：{raw}"))?;
                i += 2;
            }
            "--max-ratio" => {
                let raw = next_val(args, i, "--max-ratio")?;
                let v = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                    .ok_or_else(|| format!("--max-ratio 应为 0.0..=1.0 的浮点数：{raw}"))?;
                out.diff.max_changed_ratio = v;
                i += 2;
            }
            "--baseline-dir" => {
                let raw = next_val(args, i, "--baseline-dir")?;
                out.baseline_dir = Some(PathBuf::from(raw));
                i += 2;
            }
            "--diff-dir" => {
                let raw = next_val(args, i, "--diff-dir")?;
                out.diff_dir = Some(PathBuf::from(raw));
                i += 2;
            }
            other => return Err(format!("未知参数：{other}")),
        }
    }
    Ok(out)
}

fn next_val<'a>(args: &'a [String], idx: usize, flag: &str) -> Result<&'a str, String> {
    args.get(idx + 1)
        .map(String::as_str)
        .filter(|v| !v.starts_with("--"))
        .ok_or_else(|| format!("{flag} 缺少参数值"))
}

fn target_dir(root: &Path) -> PathBuf {
    env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
}

fn ensure_voocat_binary(root: &Path) -> Result<PathBuf, String> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .current_dir(root)
        .args(["build", "-q", "-p", "voocat", "--bin", "voocat"])
        .status()
        .map_err(|e| format!("无法启动 cargo build：{e}"))?;
    if !status.success() {
        return Err("编译 voocat 失败".into());
    }
    let exe = if cfg!(windows) {
        "voocat.exe"
    } else {
        "voocat"
    };
    let bin = target_dir(root).join("debug").join(exe);
    if !bin.is_file() {
        return Err(format!("未找到编译产物：{}", bin.display()));
    }
    Ok(bin)
}

fn render_case(voocat_bin: &Path, case: &SnapshotCase, out_path: &Path) -> Result<(), String> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    }
    let output = Command::new(voocat_bin)
        .arg("render")
        .args(case.render_args)
        .args(["--scale", "1", "--out"])
        .arg(out_path)
        .output()
        .map_err(|e| format!("执行 voocat render 失败：{e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "渲染 {} 失败（exit={:?}）：{}",
            case.name,
            output.status.code(),
            stderr.trim()
        ));
    }
    Ok(())
}

fn run_update(voocat_bin: &Path, baseline_dir: &Path, cases: &[&SnapshotCase]) -> i32 {
    if let Err(e) = fs::create_dir_all(baseline_dir) {
        eprintln!("snapshots: 创建基线目录失败：{e}");
        return 1;
    }
    let mut total_bytes = 0u64;
    for case in cases {
        let dst = baseline_dir.join(format!("{}.png", case.name));
        if let Err(msg) = render_case(voocat_bin, case, &dst) {
            eprintln!("snapshots: {msg}");
            return 1;
        }
        let sz = fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
        total_bytes += sz;
    }
    println!(
        "snapshots: 已更新 {} 张基线快照到 {}（总计 {:.1} KiB）",
        cases.len(),
        baseline_dir.display(),
        total_bytes as f64 / 1024.0
    );
    0
}

fn run_compare(
    root: &Path,
    voocat_bin: &Path,
    baseline_dir: &Path,
    diff_dir: &Path,
    cases: &[&SnapshotCase],
    cfg: DiffConfig,
) -> i32 {
    let actual_dir = diff_dir.join("actual");
    let mut passed = 0usize;
    let mut failed = 0usize;

    for case in cases {
        let baseline_path = baseline_dir.join(format!("{}.png", case.name));
        let actual_path = actual_dir.join(format!("{}.png", case.name));
        let mask_path = diff_dir.join(format!("{}.diff.png", case.name));

        if let Err(msg) = render_case(voocat_bin, case, &actual_path) {
            eprintln!("snapshots: FAIL {} — {msg}", case.name);
            failed += 1;
            continue;
        }
        let baseline_bytes = match fs::read(&baseline_path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                eprintln!(
                    "snapshots: FAIL {} — 缺少基线 {}（请运行 `cargo run -p xtask -- snapshots --update`）",
                    case.name,
                    to_slash(baseline_path.strip_prefix(root).unwrap_or(&baseline_path))
                );
                failed += 1;
                continue;
            }
            Err(e) => {
                eprintln!("snapshots: FAIL {} — 读取基线失败：{e}", case.name);
                failed += 1;
                continue;
            }
        };
        let actual_bytes = match fs::read(&actual_path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("snapshots: FAIL {} — 读取渲染输出失败：{e}", case.name);
                failed += 1;
                continue;
            }
        };
        let (baseline_img, actual_img) = match (
            png::decode_png(&baseline_bytes),
            png::decode_png(&actual_bytes),
        ) {
            (Ok(b), Ok(a)) => (b, a),
            (Err(e), _) => {
                eprintln!("snapshots: FAIL {} — 解码基线 PNG 失败：{e}", case.name);
                failed += 1;
                continue;
            }
            (_, Err(e)) => {
                eprintln!("snapshots: FAIL {} — 解码当前 PNG 失败：{e}", case.name);
                failed += 1;
                continue;
            }
        };

        let (report, mask) = compare_rgba(&baseline_img, &actual_img, cfg);
        if report.passed {
            let _ = fs::remove_file(&actual_path);
            let _ = fs::remove_file(&mask_path);
            passed += 1;
            continue;
        }

        failed += 1;
        let mask_note = match mask.and_then(|m| png::encode_png(&m).ok()) {
            Some(bytes) if fs::write(&mask_path, &bytes).is_ok() => {
                to_slash(mask_path.strip_prefix(root).unwrap_or(&mask_path))
            }
            _ => "<写入掩码失败>".to_string(),
        };
        if report.size_mismatch {
            eprintln!(
                "snapshots: FAIL {} — 尺寸变化 baseline={}x{} actual={}x{}, mask={mask_note}",
                case.name,
                report.baseline_size.0,
                report.baseline_size.1,
                report.actual_size.0,
                report.actual_size.1,
            );
        } else {
            eprintln!(
                "snapshots: FAIL {} — changed={}/{} ({:.3}%), max_delta={}, mask={mask_note}",
                case.name,
                report.changed_pixels,
                report.total_pixels,
                report.changed_ratio * 100.0,
                report.max_channel_delta,
            );
        }
    }

    if failed == 0 {
        let _ = fs::remove_dir(&actual_dir);
        println!(
            "snapshots: 通过（{passed}/{} 张视觉回归快照一致，容差 ch<={}、ratio<={:.3}%）",
            cases.len(),
            cfg.max_channel_diff,
            cfg.max_changed_ratio * 100.0
        );
        0
    } else {
        eprintln!(
            "snapshots: 失败（通过 {passed}，失败 {failed}；差异掩码与实渲染图见 {}）",
            to_slash(diff_dir.strip_prefix(root).unwrap_or(diff_dir))
        );
        1
    }
}
