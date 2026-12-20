//! 脑子的工具表、mod 工具替换与聊天流式预览单元测试。
//! 子模块导航：日志脱敏追踪与落盘单测 logging。

mod logging;

use super::*;

#[test]
fn tool_schema_is_well_formed() {
    let tools = tool_defs();
    let names: Vec<_> = tools.iter().map(|t| t.function.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "stretch",
            "pounce",
            "drink",
            "eat",
            "knead",
            "groom",
            "yawn",
            "nap",
            "react_mood",
            "remember",
            "forget",
            "set_reminder",
            "list_reminders",
            "cancel_reminder"
        ]
    );
    for tool in &tools {
        let schema = tool.function.parameters.as_ref().unwrap();
        assert_eq!(schema["type"], "object");
        // required 里列的属性必须在 properties 里。
        if let Some(required) = schema["required"].as_array() {
            for r in required {
                assert!(schema["properties"].get(r.as_str().unwrap()).is_some());
            }
        }
    }
    // set_reminder 支持 in_minutes / at / daily_at / every_minutes 四选一，仅 text 必填。
    let rem_schema = tools
        .iter()
        .find(|t| t.function.name == "set_reminder")
        .unwrap()
        .function
        .parameters
        .as_ref()
        .unwrap();
    for key in [
        "text",
        "in_minutes",
        "at",
        "daily_at",
        "weekdays",
        "every_minutes",
        "from",
        "to",
    ] {
        assert!(
            rem_schema["properties"].get(key).is_some(),
            "缺少属性 {key}"
        );
    }
    assert_eq!(rem_schema["required"], serde_json::json!(["text"]));
    let list_schema = tools
        .iter()
        .find(|t| t.function.name == "list_reminders")
        .unwrap()
        .function
        .parameters
        .as_ref()
        .unwrap();
    assert_eq!(
        list_schema["properties"]["include_done"]["type"],
        serde_json::json!("boolean")
    );
    let cancel_schema = tools
        .iter()
        .find(|t| t.function.name == "cancel_reminder")
        .unwrap()
        .function
        .parameters
        .as_ref()
        .unwrap();
    assert_eq!(
        cancel_schema["properties"]["id"]["type"],
        serde_json::json!("string")
    );
    assert_eq!(cancel_schema["required"], serde_json::json!(["id"]));
    // 整份清单能序列化成请求体。
    serde_json::to_string(&tools).unwrap();
}

#[test]
fn builtin_tool_names_match_the_runtime_list() {
    // 运行时靠这份名单判断一个工具名调不调得到，两处不一致时 sim-tool 会把自带的工具当成不认识。
    let builtin = tool_defs();
    let names: Vec<_> = builtin.iter().map(|t| t.function.name.as_str()).collect();
    assert_eq!(names, super::super::super::driver::BUILTIN_TOOLS);
}

#[test]
fn mod_tools_join_the_table_and_replace_as_a_whole() {
    let (seen_tx, seen_rx) = mpsc::channel::<Job>();
    let mut brain = Brain::fake(Memory::default(), move |job| {
        let _ = seen_tx.send(Job {
            id: job.id,
            messages: job.messages.clone(),
            tools: job.tools.clone(),
        });
        Err(LlmError::Stream("测试不开网络".into()))
    });
    let extra = ToolDef::function(
        "night-owl__nudge",
        "催主人去睡",
        serde_json::json!({"type": "object"}),
    );
    let persona = PersonaExtra {
        traits: "夜深了会犯困".into(),
        style: "说话客气".into(),
    };
    brain.set_mod_context(vec![extra.clone()], vec![persona]);
    assert!(brain.ask(
        &world(),
        LocalTime(13 * 3600),
        Ask::Chat {
            text: "在吗".into()
        }
    ));
    wait_outcomes(&mut brain);
    let job = seen_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let names: Vec<_> = job.tools.iter().map(|t| t.function.name.as_str()).collect();
    // 自带的在前，mod 的在后。
    assert_eq!(
        &names[..tool_defs().len()],
        super::super::super::driver::BUILTIN_TOOLS
    );
    assert_eq!(&names[tool_defs().len()..], ["night-owl__nudge"]);
    let system = job.messages[0].content.as_str();
    assert!(system.contains("夜深了会犯困"), "{system}");
    assert!(system.contains("说话客气"), "{system}");
    // 重载后 mod 没了：工具与人设整份换掉，不残留。
    brain.set_mod_context(Vec::new(), Vec::new());
    assert_eq!(
        brain.tool_names(),
        super::super::super::driver::BUILTIN_TOOLS
    );
}

#[test]
fn chat_streams_incremental_preview_before_completion() {
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let mut brain = Brain::fake_streaming(Memory::default(), move |_job, on_delta| {
        on_delta("喵，");
        let _ = gate_rx.recv();
        on_delta("我在呢");
        Ok(reply("喵，我在呢", vec![]))
    });
    assert!(!brain.has_pending_chat());
    assert!(brain.ask(
        &world(),
        LocalTime(0),
        Ask::Chat {
            text: "在吗".into()
        }
    ));
    assert!(brain.has_pending_chat());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut preview = None;
    while preview.is_none() {
        assert!(std::time::Instant::now() < deadline, "未收到流式预览");
        assert!(brain.poll().is_empty());
        preview = brain.take_chat_preview();
        if preview.is_none() {
            thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    assert_eq!(preview.as_deref(), Some("喵，"));
    drop(gate_tx);
    let outcomes = wait_outcomes(&mut brain);
    assert_eq!(outcomes.len(), 1);
    assert!(!brain.has_pending_chat());
    assert!(brain.take_chat_preview().is_none());
}
