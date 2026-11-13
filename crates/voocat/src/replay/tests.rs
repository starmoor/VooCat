//! `voocat replay` 脱敏录制、确定性回放、隐私门控与异常输入单元测试。

use std::io::Cursor;

use super::{
    dto::{
        FORMAT_VERSION, MAX_LINE_BYTES, ReplayEvent, ReplayHeader, ReplayWriter,
        write_sample_ndjson,
    },
    runner::{ReplayOptions, run_replay, run_replay_reader},
};

#[test]
fn sample_ndjson_round_trip_is_100_percent_deterministic_and_clean() {
    let dir = std::env::temp_dir().join(format!("voocat-replay-test-{}", std::process::id()));
    let path = dir.join("sample.ndjson");
    let count = write_sample_ndjson(&path).expect("应成功写出示例录制文件");
    assert!(count >= 20, "示例应覆盖多场景事件，实际 {count}");

    // 验证脱敏约束：不得序列化窗口标题或可执行路径字段。
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(!raw.contains("\"title\""));
    assert!(!raw.contains("\"exe\""));

    // 连续两次离线回放必须产出 100% 一致的报告且零违规。
    let r1 = run_replay(&path, ReplayOptions::default()).expect("首次回放应成功");
    let r2 = run_replay(&path, ReplayOptions::default()).expect("二次回放应成功");
    assert_eq!(r1, r2, "两次回放报告必须完全确定性一致");
    assert!(r1.ok, "不变量应零违规：{:?}", r1.violations);
    assert_eq!(r1.events_processed, count);
    assert!(r1.effects_emitted > 0);
    assert!(r1.speech_count >= 1, "番茄钟休息点应触发提醒气泡");
    assert_eq!(r1.pomodoro_phase, "idle");

    // 验证 --steps 截断只处理前 N 条事件。
    let partial = run_replay(
        &path,
        ReplayOptions {
            max_steps: Some(5),
            check_invariants: true,
        },
    )
    .unwrap();
    assert_eq!(partial.events_processed, 5);
    assert!(partial.ok);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn privacy_gate_replay_has_zero_violations() {
    let mut buf = Vec::new();
    {
        let mut w = ReplayWriter::new(&mut buf);
        w.write_header(&ReplayHeader {
            version: FORMAT_VERSION,
            seed: 7,
            pos: [800, 752],
            size: [192, 288],
            work: [0, 0, 1920, 1040],
            scale: 1.0,
            window_terrain: true,
            snapshot: None,
        })
        .unwrap();
        w.write_event(&ReplayEvent::Tick { now_ms: 1_000 }).unwrap();
        w.write_event(&ReplayEvent::Pomodoro {
            action: "start".into(),
            focus_mins: Some(1),
            break_mins: Some(1),
            now_ms: Some(1_000),
        })
        .unwrap();
        // 密码框聚焦期间触发番茄钟休息点，不得泄露提醒气泡。
        w.write_event(&ReplayEvent::PasswordFocus {
            active: true,
            now_ms: Some(2_000),
        })
        .unwrap();
        w.write_event(&ReplayEvent::Tick { now_ms: 61_000 })
            .unwrap();
        w.write_event(&ReplayEvent::PasswordFocus {
            active: false,
            now_ms: Some(62_000),
        })
        .unwrap();
        w.write_event(&ReplayEvent::Tick { now_ms: 62_100 })
            .unwrap();
    }
    let report = run_replay_reader(Cursor::new(buf), ReplayOptions::default()).unwrap();
    assert!(report.ok, "隐私门控场景应零违规：{:?}", report.violations);
    assert_eq!(report.speech_count, 0, "捂眼期间不应弹出休息气泡");
    assert_eq!(report.pomodoro_phase, "break");
}

#[test]
fn malformed_ndjson_inputs_return_clear_errors() {
    // 1. 空文件
    assert!(
        run_replay_reader(Cursor::new(""), ReplayOptions::default())
            .unwrap_err()
            .contains("header")
    );

    // 2. 缺失 header（首行直接是事件）
    let no_header = r#"{"kind":"event","type":"tick","now_ms":100}"#;
    assert!(
        run_replay_reader(Cursor::new(no_header), ReplayOptions::default())
            .unwrap_err()
            .contains("缺失 header")
    );

    // 3. 非法版本
    let bad_ver = r#"{"kind":"header","version":99,"seed":1,"pos":[0,0],"size":[192,288],"work":[0,0,1920,1040]}"#;
    assert!(
        run_replay_reader(Cursor::new(bad_ver), ReplayOptions::default())
            .unwrap_err()
            .contains("不支持的录制格式版本")
    );

    // 4. 未知事件类型
    let unknown_ev = concat!(
        r#"{"kind":"header","version":1,"seed":1,"pos":[0,0],"size":[192,288],"work":[0,0,1920,1040]}"#,
        "\n",
        r#"{"kind":"event","type":"teleport_to_mars"}"#
    );
    assert!(
        run_replay_reader(Cursor::new(unknown_ev), ReplayOptions::default())
            .unwrap_err()
            .contains("第 2 行解析失败")
    );

    // 5. 超长行（> 64 KiB）
    let header_line = r#"{"kind":"header","version":1,"seed":1,"pos":[0,0],"size":[192,288],"work":[0,0,1920,1040]}"#;
    let huge_line = format!("{header_line}\n{}\n", " ".repeat(MAX_LINE_BYTES + 16));
    assert!(
        run_replay_reader(Cursor::new(huge_line), ReplayOptions::default())
            .unwrap_err()
            .contains("单行上限")
    );

    // 6. windows 拒绝未脱敏字段（deny_unknown_fields）
    let leaky_win = concat!(
        r#"{"kind":"header","version":1,"seed":1,"pos":[0,0],"size":[192,288],"work":[0,0,1920,1040]}"#,
        "\n",
        r#"{"kind":"event","type":"windows","windows":[{"id":1,"rect":[0,0,100,100],"title":"secret"}]}"#
    );
    assert!(
        run_replay_reader(Cursor::new(leaky_win), ReplayOptions::default()).is_err(),
        "windows 应拒绝携带原始 title 字段"
    );
}
