//! `mods_smoke` 离线冒烟引擎的单元测试（正常 mod、抛错熔断、越权拦截与死循环预算保护）。

use std::{
    sync::atomic::Ordering,
    time::{SystemTime, UNIX_EPOCH},
};

use super::*;

fn write_test_mod(tag: &str, id: &str, permissions: &str, script: &str) -> (PathBuf, PathBuf) {
    let seq = stage::STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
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

fn temp_mod_root(tag: &str, id: &str) -> (PathBuf, PathBuf) {
    let seq = stage::STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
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
    (root, dir)
}

fn snapshot_tree(root: &Path) -> Vec<(String, bool, u64)> {
    fn walk(base: &Path, cur: &Path, out: &mut Vec<(String, bool, u64)>) {
        let mut entries: Vec<_> = fs::read_dir(cur).unwrap().map(|e| e.unwrap()).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let rel = path
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let meta = fs::symlink_metadata(&path).unwrap();
            let is_dir = meta.file_type().is_dir();
            out.push((rel, is_dir, if is_dir { 0 } else { meta.len() }));
            if is_dir {
                walk(base, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

fn make_ihdr_prefix(width: u32, height: u32) -> Vec<u8> {
    let mut buf = whisker_mod::PNG_MAGIC.to_vec();
    buf.extend_from_slice(&13u32.to_be_bytes());
    buf.extend_from_slice(b"IHDR");
    buf.extend_from_slice(&width.to_be_bytes());
    buf.extend_from_slice(&height.to_be_bytes());
    buf.extend_from_slice(&[8, 6, 0, 0, 0]);
    buf
}

#[test]
fn smoke_passes_for_all_official_example_mods() {
    const KNOWN_EXAMPLES: &[&str] = &[
        "cozy-lines-v2",
        "night-owl",
        "pixel-cat-v2",
        "polite-cat",
        "shadow-cat",
        "summer-soda",
        "winter-snow",
    ];
    let examples_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/mods");
    let before = snapshot_tree(&examples_root);
    let mut dirs: Vec<String> = fs::read_dir(&examples_root)
        .unwrap()
        .map(|e| e.unwrap())
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            if name.starts_with('.') || name == "__MACOSX" {
                return None;
            }
            e.file_type().ok()?.is_dir().then_some(name)
        })
        .collect();
    dirs.sort();
    assert!(
        dirs.len() >= KNOWN_EXAMPLES.len(),
        "官方示例 mod 数量不足：{dirs:?}"
    );
    for expected in KNOWN_EXAMPLES {
        assert!(
            dirs.iter().any(|d| d == expected),
            "缺少官方示例 mod {expected}，实际：{dirs:?}"
        );
    }

    for id in &dirs {
        let dir = examples_root.join(id);
        let report = smoke_check_dir(&dir);
        assert!(report.ok, "官方示例 {id} 离线冒烟失败：{report:?}");
        assert!(
            report.failures.is_empty(),
            "官方示例 {id} 产生失败项：{report:?}"
        );
        assert!(
            !report.disabled_during_smoke,
            "官方示例 {id} 冒烟期间被熔断：{report:?}"
        );
    }
    assert_eq!(
        snapshot_tree(&examples_root),
        before,
        "官方示例目录在全量冒烟后不应出现任何残留变动"
    );
}

#[test]
fn check_and_smoke_reject_broken_sprite_mods() {
    let real_idle = fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/mods/pixel-cat-v2/assets/idle.png"),
    )
    .unwrap();
    let mut corrupt_zlib = make_ihdr_prefix(16, 16);
    corrupt_zlib.extend_from_slice(b"corrupted-zlib-payload");
    let oversized_dim = make_ihdr_prefix(whisker_render::sprite_pack::MAX_STRIP_DIM + 1, 1);
    let oversized_bytes = make_ihdr_prefix(2048, 2048);

    type BrokenSpriteCase<'a> = (
        &'a str,
        u32,
        Option<&'a [u8]>,
        &'a [&'a str],
        Option<&'a str>,
    );
    let cases: &[BrokenSpriteCase<'_>] = &[
        ("missing", 2, None, &["读不出来"], None),
        (
            "indivisible",
            3,
            Some(&real_idle),
            &["32", "3", "整除"],
            None,
        ),
        ("corrupt", 2, Some(&corrupt_zlib), &["解码失败"], None),
        (
            "overdim",
            1,
            Some(&oversized_dim),
            &["超过上限"],
            Some("PNG 解码失败"),
        ),
        (
            "overbytes",
            1,
            Some(&oversized_bytes),
            &["超过上限"],
            Some("PNG 解码失败"),
        ),
    ];

    for (tag, frames, png, expected_terms, forbidden_term) in cases {
        let id = format!("bad-sprite-{tag}");
        let (root, dir) = temp_mod_root(&format!("sprite-{tag}"), &id);
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(
            dir.join("mod.toml"),
            format!(
                "id = \"{id}\"\nname = \"损坏序列帧\"\nversion = \"0.1.0\"\napi_version = 2\ncapabilities = [\"sprites\"]\n"
            ),
        )
        .unwrap();
        fs::write(
            dir.join("sprites.toml"),
            format!("[idle]\nfile = \"assets/idle.png\"\nframes = {frames}\nfps = 4\n"),
        )
        .unwrap();
        if let Some(bytes) = png {
            fs::write(dir.join("assets/idle.png"), bytes).unwrap();
        }

        let err = check_static(&dir).expect_err(&format!("用例 {tag} 的 check_static 应返回错误"));
        let report = smoke_check_dir(&dir);
        assert!(
            !report.ok,
            "用例 {tag} 的 smoke_check_dir 应失败：{report:?}"
        );
        assert!(
            !report.failures.is_empty(),
            "用例 {tag} 应包含失败详情：{report:?}"
        );
        for msg in [err.as_str(), report.failures[0].as_str()] {
            assert!(
                msg.contains("idle") && msg.contains("assets/idle.png"),
                "用例 {tag} 错误应含行为键与相对路径：{msg}"
            );
            for term in *expected_terms {
                assert!(msg.contains(term), "用例 {tag} 缺少关键词 {term:?}：{msg}");
            }
            if let Some(forbid) = forbidden_term {
                assert!(
                    !msg.contains(forbid),
                    "用例 {tag} 不应包含 {forbid:?}：{msg}"
                );
            }
        }
        let _ = fs::remove_dir_all(&root);
    }
}

#[test]
fn smoke_and_check_keep_source_and_parent_dirs_read_only() {
    let script = r#"
voocat.kv.set("boot_flag", "1")
voocat.on("speech", function(_)
    voocat.kv.set("speech_seen", "yes")
    return "喵~"
end)
"#;
    let (root, dir) = write_test_mod("readonly", "kv-writer", "\"speak\"", script);
    let before = snapshot_tree(&root);

    check_static(&dir).unwrap();
    let report = smoke_check_dir(&dir);
    assert!(report.ok, "{report:?}");
    assert!(report.failures.is_empty(), "{report:?}");
    assert!(!dir.join(".kv").exists(), "源 mod 目录不应生成 .kv");
    assert!(!root.join(".kv").exists(), "源 mod 上级目录不应生成 .kv");
    assert_eq!(snapshot_tree(&root), before, "冒烟不应修改源目录或上级目录");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn describe_check_appends_sprites_only_when_non_empty() {
    let base = json!({
        "id": "demo",
        "name": "示例",
        "version": "0.1.0",
        "tools": [],
        "hooks": {"speech": 0, "signal": 0},
        "timers": []
    });
    let mut with_empty = base.clone();
    with_empty["sprites"] = json!([]);
    let mut with_null = base.clone();
    with_null["sprites"] = json!(null);

    let out_absent = super::super::describe_check(&base);
    let out_empty = super::super::describe_check(&with_empty);
    let out_null = super::super::describe_check(&with_null);
    assert_eq!(out_absent, out_empty);
    assert_eq!(out_absent, out_null);
    assert!(!out_absent.contains("序列帧"), "{out_absent}");

    let mut with_one = base.clone();
    with_one["sprites"] =
        json!([{"key": "idle", "file": "assets/idle.png", "frames": 2, "fps": 4}]);
    let out_one = super::super::describe_check(&with_one);
    assert!(
        out_one.ends_with("\n序列帧 idle（2 帧 @ 4 fps）"),
        "{out_one}"
    );

    let mut with_two = base;
    with_two["sprites"] = json!([
        {"key": "idle", "file": "assets/idle.png", "frames": 2, "fps": 4},
        {"key": "walk", "file": "assets/walk.png", "frames": 4, "fps": 8}
    ]);
    let out_two = super::super::describe_check(&with_two);
    assert!(
        out_two.ends_with("\n序列帧 idle（2 帧 @ 4 fps）、walk（4 帧 @ 8 fps）"),
        "{out_two}"
    );
}
