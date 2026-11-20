//! R21 接线的 CLI 参数解析、帮助文案与错误分支测试。

use super::*;

#[test]
fn help_text_documents_r21_commands() {
    assert!(USAGE.contains("doctor"), "缺少 doctor 帮助项");
    assert!(USAGE.contains("[--out <路径|->]"), "doctor 缺少 --out 说明");
    assert!(USAGE.contains("[--smoke]"), "mod check 缺少 --smoke 说明");
    for flag in ["--daily", "--in", "--once", "--every"] {
        assert!(USAGE.contains(flag), "reminder add 帮助缺少 {flag}");
    }
}

#[test]
fn doctor_and_mod_check_smoke_option_errors() {
    // doctor 拒绝未知选项与缺值选项，接受 --id 与 --out。
    assert!(dispatch(&["doctor".into(), "--nope".into()]).is_err());
    assert!(dispatch(&["doctor".into(), "--id".into()]).is_err());
    assert!(dispatch(&["doctor".into(), "--out".into()]).is_err());
    assert!(dispatch(&["doctor".into(), "extra".into()]).is_err());
    let doctor_opts = Opts::parse(&["--id", "cat-1", "--out", "-"], &["id", "out"], &[]).unwrap();
    assert_eq!(doctor_opts.get("id"), Some("cat-1"));
    assert_eq!(doctor_opts.get("out"), Some("-"));

    // mod check 接受 --smoke，缺目录或未知选项报用法错误。
    assert!(dispatch(&["mod".into(), "check".into(), "--smoke".into()]).is_err());
    assert!(
        dispatch(&[
            "mod".into(),
            "check".into(),
            "some-dir".into(),
            "--nope".into(),
        ])
        .is_err()
    );
    let smoke_opts = Opts::parse(&["--smoke"], &[], &["smoke"]).unwrap();
    assert!(smoke_opts.has("smoke"));
}

#[test]
fn reminder_add_three_modes_validation_and_errors() {
    let parse_add = |args: &[&str]| {
        Opts::parse(
            args,
            &[
                "text", "every", "from", "to", "daily", "in", "once", "instance",
            ],
            &[],
        )
    };
    assert!(parse_add(&["--text", "早安", "--daily", "09:30"]).is_ok());
    assert!(parse_add(&["--text", "喝水", "--in", "15m"]).is_ok());
    assert!(parse_add(&["--text", "开会", "--once", "2026-12-20 14:30"]).is_ok());
    assert!(
        parse_add(&[
            "--text", "休息", "--every", "45m", "--from", "9:00", "--to", "18:00"
        ])
        .is_ok()
    );

    let usage_errors: &[&[&str]] = &[
        &["reminder", "add", "--text", "hi", "--daily", "25:00"],
        &["reminder", "add", "--text", "hi", "--in", "0m"],
        &["reminder", "add", "--text", "hi", "--once", "not-a-time"],
        &[
            "reminder", "add", "--text", "hi", "--every", "45m", "--daily", "09:30",
        ],
        &[
            "reminder", "add", "--text", "hi", "--daily", "09:30", "--from", "08:00", "--to",
            "18:00",
        ],
        &["reminder", "add", "--text", "hi", "--unknown", "1"],
    ];
    for args in usage_errors {
        let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        assert!(dispatch(&v).is_err(), "{args:?}");
    }
}
