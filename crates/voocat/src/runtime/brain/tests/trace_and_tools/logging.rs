//! 脑子的请求/响应日志脱敏追踪与落盘单元测试。

use super::super::*;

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
