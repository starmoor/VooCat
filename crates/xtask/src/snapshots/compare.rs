//! 视觉回归快照逐张对比与差异掩码输出。

use std::{fs, io, path::Path};

use super::{
    super::to_slash,
    cases::SnapshotCase,
    diff::{DiffConfig, compare_rgba},
    png, render_case,
};

pub(super) fn run_compare(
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
