//! 脑子的工具表、mod 工具替换、聊天流式预览与日志脱敏/落盘单元测试。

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

#[test]
fn trace_logs_cover_chat_react_statuses_and_tool_names_only() {
    use whisker_core::logging::LogLevel::{Info, Warn};
    let mut seq = 0usize;
    let mut brain = Brain::fake_with_secret("glm-5.4", "", Memory::default(), move |_job| {
        seq += 1;
        match seq {
            1 => Ok(ChatOutcome {
                content: "“早安喵”".into(),
                reasoning: "想一下".into(),
                tool_calls: vec![whisker_llm::ToolCall::new(
                    "c1",
                    "stretch",
                    r#"{"note":"secret_arg_val"}"#,
                )],
                finish_reason: "stop".into(),
                ..ChatOutcome::default()
            }),
            2 => Ok(ChatOutcome {
                content: "   ".into(),
                tool_calls: vec![whisker_llm::ToolCall::new("c2", "drink", "{}")],
                finish_reason: "tool_calls".into(),
                ..ChatOutcome::default()
            }),
            3 | 4 => Ok(ChatOutcome {
                content: "  \n ".into(),
                finish_reason: "length".into(),
                ..ChatOutcome::default()
            }),
            5 => Err(LlmError::Status(429, "频率受限".into())),
            _ => std::panic::resume_unwind(Box::new("worker boom")),
        }
    });
    let w = world();
    let run = |b: &mut Brain, ask: Ask| {
        assert!(b.ask(&w, LocalTime(0), ask));
        let _ = wait_outcomes(b);
        b.take_logs()
    };

    let logs = run(
        &mut brain,
        Ask::Chat {
            text: "早安".into(),
        },
    );
    assert_eq!(logs.len(), 2);
    assert_eq!((logs[0].level, logs[1].level), (Info, Info));
    assert!(
        logs[0]
            .message
            .contains("req chat model=glm-5.4 msg=\"早安\"")
    );
    assert!(
        logs[1].message.contains("resp chat model=glm-5.4")
            && logs[1].message.contains(
                "ms status=ok finish=stop tools=[stretch] reasoning_chars=3 text=\"早安喵\""
            )
            && !logs[1].message.contains("secret_arg_val"),
        "{:?}",
        logs[1]
    );
    let logs = run(
        &mut brain,
        Ask::React {
            reason: Reason::Reminder {
                id: "private-rem-42".into(),
            },
            fallback: "喝水啦".into(),
            ms: 5000,
        },
    );
    assert_eq!(logs[1].level, Info);
    assert!(
        logs[0].message.contains("req react(reminder)")
            && !logs[0].message.contains("private-rem-42")
            && logs[1].message.contains("status=tool_only")
            && logs[1].message.contains("tools=[drink]"),
        "{logs:?}"
    );
    let chat = |t: &str| Ask::Chat { text: t.into() };
    let logs = run(&mut brain, chat("空吗"));
    assert_eq!(logs[1].level, Warn);
    assert!(
        logs[1]
            .message
            .contains("status=empty finish=length raw_chars=4")
    );
    let logs = run(
        &mut brain,
        Ask::React {
            reason: Reason::Water,
            fallback: "喝水".into(),
            ms: 5000,
        },
    );
    assert_eq!(logs[1].level, Info);
    assert!(logs[1].message.contains("status=empty"));
    let logs = run(&mut brain, chat("限流"));
    assert_eq!(logs[1].level, Warn);
    assert!(logs[1].message.contains("status=err(429)"));
    let logs = run(&mut brain, chat("崩了"));
    assert_eq!(logs[1].level, Warn);
    assert!(logs[1].message.contains("status=err(transport)"));
    assert!(brain.take_logs().is_empty());
    for i in 0..(trace::LOG_CAP + 10) {
        brain.push_log(BrainLog {
            level: Info,
            message: format!("m{i}"),
        });
    }
    let drained = brain.take_logs();
    assert_eq!(
        (drained.len(), drained[0].message.as_str()),
        (trace::LOG_CAP, "m10")
    );
}

#[test]
fn poll_brain_flushes_llm_logs_to_file_and_debug_log() {
    use crate::runtime::tests as rt;
    use whisker_core::{
        geom::Point,
        logging::{LogLevel, Logger},
    };
    let log_path = std::env::temp_dir().join(format!("voocat-r7-llm-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log_path);
    let (mut app, _rx) = rt::app(rt::monitors(), Point::new(0, 0), None);
    app.logger = Logger::to_file(LogLevel::Info, &log_path).unwrap();
    let mut turn = 0usize;
    app.brain = Some(Brain::fake_with_secret(
        "glm-5.4",
        "sk-live-secret-xyz999",
        Memory {
            notes: vec!["主人住址秘密123".into()],
        },
        move |_| {
            turn += 1;
            if turn == 1 {
                Ok(reply("在的喵", vec![]))
            } else {
                Err(LlmError::Status(
                    401,
                    "bad Bearer leak-tok-555 sk-live-secret-xyz999".into(),
                ))
            }
        },
    ));
    for prompt in ["在吗", "再问一次"] {
        let local = app.local_now();
        assert!(app.brain.as_mut().unwrap().ask(
            &app.world,
            local,
            Ask::Chat {
                text: prompt.into()
            }
        ));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.brain.as_ref().unwrap().pending_count() > 0 {
            assert!(std::time::Instant::now() < deadline);
            app.poll_brain();
            thread::sleep(std::time::Duration::from_millis(5));
        }
        app.poll_brain();
    }
    let file_text = std::fs::read_to_string(&log_path).unwrap();
    let _ = std::fs::remove_file(&log_path);
    for (name, text) in [("file", &file_text), ("debug", &app.debug_log_text)] {
        let req_pos = text
            .find("req chat model=glm-5.4 msg=\\\"在吗\\\"")
            .or_else(|| text.find("req chat model=glm-5.4 msg=\"在吗\""));
        let resp_pos = text.find("resp chat model=glm-5.4");
        assert!(req_pos.is_some() && resp_pos.is_some(), "{name}: {text}");
        assert!(req_pos.unwrap() < resp_pos.unwrap(), "{name}: {text}");
        assert!(
            text.contains("status=ok") && text.contains("status=err(401)"),
            "{name}: {text}"
        );
        for s in ["sk-live-secret-xyz999", "leak-tok-555", "主人住址秘密123"] {
            assert!(!text.contains(s), "{name} leaked {s}: {text}");
        }
    }
    assert!(file_text.contains("\"target\":\"llm\"") && app.debug_log_text.contains("[llm]"));
}
