//! `xtask snapshots` 离线确定性单元测试：覆盖 PNG 编解码、像素差异判定、掩码生成与 CLI 参数校验。

use std::collections::HashSet;

use super::{
    cases::CASES,
    diff::{DiffConfig, compare_rgba},
    parse_args,
    png::{RgbaImage, decode_png, encode_png},
};

fn solid_image(w: u32, h: u32, rgba: [u8; 4]) -> RgbaImage {
    let mut img = RgbaImage::empty(w, h);
    for px in img.rgba.chunks_exact_mut(4) {
        px.copy_from_slice(&rgba);
    }
    img
}

#[test]
fn png_encode_and_decode_roundtrip_preserves_rgba() {
    let mut img = RgbaImage::empty(17, 9);
    for y in 0..img.height {
        for x in 0..img.width {
            let i = ((y * img.width + x) * 4) as usize;
            img.rgba[i] = (x * 13 % 256) as u8;
            img.rgba[i + 1] = (y * 29 % 256) as u8;
            img.rgba[i + 2] = ((x + y) * 7 % 256) as u8;
            img.rgba[i + 3] = if (x + y) % 3 == 0 { 0 } else { 220 };
        }
    }
    let encoded = encode_png(&img).expect("编码 PNG 不应失败");
    let decoded = decode_png(&encoded).expect("解码刚编码的 PNG 不应失败");
    assert_eq!(decoded, img);

    assert!(decode_png(b"not a png").is_err());
    let mut corrupt = encoded.clone();
    corrupt[12] ^= 0xff;
    assert!(decode_png(&corrupt).is_err());
}

#[test]
fn diff_passes_within_channel_tolerance_and_fails_with_magenta_mask() {
    let base = solid_image(10, 10, [100, 120, 140, 255]);
    let mut subtle = base.clone();
    subtle.rgba[0] = 102; // delta = 2 <= max_channel_diff(2)
    let (rep_ok, mask_ok) = compare_rgba(&base, &subtle, DiffConfig::default());
    assert!(rep_ok.passed);
    assert_eq!(rep_ok.changed_pixels, 0);
    assert_eq!(rep_ok.max_channel_delta, 2);
    assert!(mask_ok.is_none());

    let mut regressed = base.clone();
    // 改变 2 个像素（2% > 0.1%），通道差 40 > 2
    regressed.rgba[0] = 140;
    regressed.rgba[4] = 60;
    let (rep_fail, mask_fail) = compare_rgba(&base, &regressed, DiffConfig::default());
    assert!(!rep_fail.passed);
    assert!(!rep_fail.size_mismatch);
    assert_eq!(rep_fail.changed_pixels, 2);
    assert_eq!(rep_fail.max_channel_delta, 40);
    let mask = mask_fail.expect("失败时应生成差异掩码图");
    assert_eq!((mask.width, mask.height), (10, 10));
    assert_eq!(&mask.rgba[0..4], &[255, 0, 180, 255]);
    assert_eq!(&mask.rgba[4..8], &[255, 0, 180, 255]);
    // 未变化像素应为暗化底图
    assert_eq!(&mask.rgba[8..12], &[50, 60, 70, 85]);

    // 放宽占比容差至 5% 时应通过
    let relaxed = DiffConfig {
        max_channel_diff: 2,
        max_changed_ratio: 0.05,
    };
    let (rep_relaxed, mask_relaxed) = compare_rgba(&base, &regressed, relaxed);
    assert!(rep_relaxed.passed);
    assert!(mask_relaxed.is_none());
}

#[test]
fn diff_detects_dimension_mismatch_and_marks_red_overflow() {
    let base = solid_image(4, 4, [10, 20, 30, 255]);
    let actual = solid_image(6, 4, [10, 20, 30, 255]);
    let (rep, mask) = compare_rgba(&base, &actual, DiffConfig::default());
    assert!(!rep.passed);
    assert!(rep.size_mismatch);
    assert_eq!(rep.baseline_size, (4, 4));
    assert_eq!(rep.actual_size, (6, 4));
    assert_eq!(rep.changed_pixels, 8);
    let mask = mask.expect("尺寸不匹配时应输出差异掩码");
    assert_eq!((mask.width, mask.height), (6, 4));
    // 右侧越界列 (x=5, y=0) 标红
    let idx = 5 * 4;
    assert_eq!(&mask.rgba[idx..idx + 4], &[255, 48, 48, 255]);
}

#[test]
fn parse_args_validates_flags_and_ranges() {
    let args = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let ok = parse_args(&args(&[
        "--update",
        "--only",
        "depart",
        "--max-channel-diff",
        "5",
        "--max-ratio",
        "0.02",
        "--baseline-dir",
        "tmp/base",
        "--diff-dir",
        "tmp/diff",
    ]))
    .expect("合法参数应解析成功");
    assert!(ok.update);
    assert_eq!(ok.only.as_deref(), Some("depart"));
    assert_eq!(ok.diff.max_channel_diff, 5);
    assert!((ok.diff.max_changed_ratio - 0.02).abs() < 1e-12);

    assert!(parse_args(&args(&["--unknown"])).is_err());
    assert!(parse_args(&args(&["--only"])).is_err());
    assert!(parse_args(&args(&["--only", ""])).is_err());
    assert!(parse_args(&args(&["--max-channel-diff", "300"])).is_err());
    assert!(parse_args(&args(&["--max-ratio", "1.5"])).is_err());
    assert!(parse_args(&args(&["--max-ratio", "NaN"])).is_err());
}

#[test]
fn snapshot_cases_have_unique_safe_names_and_required_coverage() {
    let mut seen = HashSet::new();
    for case in CASES {
        assert!(!case.name.is_empty());
        assert!(!case.name.contains(['/', '\\', '.']));
        assert!(seen.insert(case.name), "重复快照名：{}", case.name);
        assert!(!case.render_args.is_empty());
    }
    for required in [
        "stand-idle",
        "sit",
        "lie",
        "groom-face",
        "panic",
        "type-keyboard",
        "knead-blanket",
        "depart-door",
        "depart-bed",
        "depart-box",
        "dizzy",
        "bubble-say",
        "peek-clip-right",
    ] {
        assert!(seen.contains(required), "缺少必测快照：{required}");
    }
}
