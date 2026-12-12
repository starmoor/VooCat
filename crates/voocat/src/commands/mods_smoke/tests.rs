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
