//! 语音钩子改写权限门禁与 Mod 加载数量上限回归测试。

use super::*;

#[test]
fn rewriting_a_line_through_the_speech_hook_needs_the_speak_permission() {
    // 交回一句新话等于让猫说话。不查的话什么权限都不声明的 mod 也能把任意一句话放进猫嘴里。
    let fx = fixture();
    let hooks = r#"
        voocat.on("speech", function() return "改写的话" end)
        voocat.on("speech", function() voocat.act("stretch") end)
        voocat.on("speech", function() return "   " end)
        "#;
    fx.add("mute", "permissions = [\"act\"]\n", hooks);
    fx.add("loud", "permissions = [\"speak\", \"act\"]\n", hooks);
    let mut host = fx.host();
    let outcome = host.on_speech("water", "该喝水啦", json!({}));
    assert_eq!(outcome.text.as_deref(), Some("改写的话"));
    // 没声明 speak 的那个：第一个钩子越权作废，交回空白的不算说话，动作照做。声明了的两个钩子都算。
    assert_eq!(
        outcome.intents,
        vec![
            Intent::Act {
                action: crate::Action::Stretch
            },
            Intent::Act {
                action: crate::Action::Stretch
            }
        ]
    );
    let failures = host.take_failures();
    assert_eq!(failures.len(), 1, "{failures:?}");
    let text = failures[0].to_string();
    assert!(
        text.contains("没有 speak") && text.contains("mod mute"),
        "{text}"
    );
}

#[test]
fn only_the_first_so_many_mods_are_loaded() {
    let fx = fixture();
    let tool = "voocat.tool { name = \"ok\", description = \"没事\", run = function() end }";
    for i in 0..40 {
        fx.add(&format!("m{i:02}"), "", tool);
    }
    let (host, reports) = load_plain(&fx);
    assert_eq!(reports.iter().filter(|r| r.ok).count(), MAX_MODS);
    let refused: Vec<&ModReport> = reports.iter().filter(|r| !r.ok).collect();
    assert_eq!(refused.len(), 40 - MAX_MODS);
    assert_eq!(refused[0].id, "m32");
    assert!(
        refused[0].message.contains("最多装 32"),
        "{}",
        refused[0].message
    );
    assert_eq!(host.tools().len(), MAX_MODS);
    // 只检查一个的 mod check 不受这个上限管。
    assert!(ModHost::check(&fx.root.join("m39")).is_ok());
}
