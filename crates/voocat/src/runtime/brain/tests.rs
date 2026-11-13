//! 脑子的单元测试：记忆、同类只排一件、死了的工作线程、请求里带着什么、换下来的工具表、话的整理、聊天历史。

use super::*;
use whisker_core::mind::Back;
use whisker_llm::Role;

#[test]
fn memory_dedups_and_caps() {
    let mut m = Memory::default();
    for i in 0..70 {
        m.remember(&format!("记忆 {i}"));
    }
    assert_eq!(m.notes.len(), MAX_MEMORY_NOTES);
    assert_eq!(m.notes[0], "记忆 10");
    m.remember("记忆 69");
    assert_eq!(m.notes.len(), MAX_MEMORY_NOTES);
    m.remember("   ");
    assert_remember_fails_on_long(&mut m);
    assert!(m.forget("记忆 1"));
    assert!(!m.forget("不存在"));
}

#[test]
fn memory_notes_are_one_clean_line() {
    // 大模型给的 note 带着换行与控制字符时并成一行，不然每次提问的提示词都被它撑乱。
    let mut m = Memory::default();
    m.remember("  主人\n爱喝咖啡\u{1} ");
    assert_eq!(m.notes, ["主人 爱喝咖啡"]);
    // 整理完一样的算重复。
    m.remember("主人 爱喝咖啡");
    assert_eq!(m.notes.len(), 1);
    // 只剩控制字符的等于没给。
    m.remember("\u{1}\n");
    assert_eq!(m.notes.len(), 1);
}

#[test]
fn a_dead_worker_hands_back_a_failure_and_frees_the_slot() {
    // 请求里崩了，工作线程没了。resume_unwind 不触发 panic hook，测试输出里不会多出一段恐慌。
    let mut brain = Brain::fake(Memory::default(), |_job| {
        std::panic::resume_unwind(Box::new("工作线程死了"))
    });
    let world = world();
    let chat = Ask::Chat {
        text: "在吗".into(),
    };
    assert!(brain.ask(&world, LocalTime(0), chat.clone()));
    // 排着的问题要带着失败交回来，不能一直占着位子。
    let outcomes = wait_outcomes(&mut brain);
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].ask, chat);
    assert!(
        matches!(&outcomes[0].result, Err(LlmError::Transport(m)) if m.contains("线程")),
        "{:?}",
        outcomes[0].result
    );
    assert_eq!(brain.pending_count(), 0);
    // 线程没了，新问题排不进去，照实说没排进去。
    assert!(!brain.ask(&world, LocalTime(0), chat));
    assert!(brain.poll().is_empty());
    assert_eq!(brain.pending_count(), 0);
}

fn assert_remember_fails_on_long(m: &mut Memory) {
    let before = m.notes.len();
    m.remember(&"长".repeat(300));
    assert_eq!(m.notes.len(), before);
}

#[test]
fn ask_refuses_a_second_of_the_same_kind_but_keeps_the_other() {
    // 应答线程压着不回，等测试放行，期间才看得出“同类只排一件”。
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let mut brain = Brain::fake(Memory::default(), move |_job| {
        let _ = release_rx.recv();
        Ok(reply("好", vec![]))
    });
    let world = world();
    let react = || Ask::React {
        reason: Reason::Water,
        fallback: "该喝水啦".into(),
        ms: 5000,
    };
    assert!(brain.ask(&world, LocalTime(0), react()));
    // 水还没回话，又到点伸懒腰：不再排，规则版的话已经说了。
    assert!(!brain.ask(&world, LocalTime(0), react()));
    // 聊天是另一件事，照排；第二句聊天同样压着。
    assert!(brain.ask(&world, LocalTime(0), Ask::Chat { text: "喵".into() }));
    assert!(!brain.ask(
        &world,
        LocalTime(0),
        Ask::Chat {
            text: "喵喵".into()
        }
    ));
    assert_eq!(brain.pending_count(), 2);
    // 放行后两件都回来，排队的位子清空。
    drop(release_tx);
    assert_eq!(wait_outcomes(&mut brain).len(), 2);
    assert_eq!(brain.pending_count(), 0);
}

#[test]
fn poll_hands_back_failures_too_and_nothing_twice() {
    let mut brain = Brain::fake(Memory::default(), |_job| {
        Err(LlmError::Status(429, "余额不足".into()))
    });
    let chat = Ask::Chat {
        text: "在吗".into(),
    };
    assert!(brain.ask(&world(), LocalTime(0), chat.clone()));
    let outcomes = wait_outcomes(&mut brain);
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].ask, chat);
    assert!(matches!(outcomes[0].result, Err(LlmError::Status(429, _))));
    // 取走了就不再有。
    assert!(brain.poll().is_empty());
}

#[test]
fn the_request_carries_memory_persona_situation_and_tools() {
    let (seen_tx, seen_rx) = mpsc::channel::<Job>();
    let memory = Memory {
        notes: vec!["主人爱喝咖啡".into()],
    };
    let mut brain = Brain::fake(memory, move |job| {
        let _ = seen_tx.send(Job {
            id: job.id,
            messages: job.messages.clone(),
            tools: job.tools.clone(),
        });
        Err(LlmError::Stream("测试不开网络".into()))
    });
    let react = Ask::React {
        reason: Reason::Returned {
            minutes: 95,
            back: Back::Long,
        },
        fallback: "回来啦".into(),
        ms: 5000,
    };
    assert!(brain.ask(&world(), LocalTime(13 * 3600), react));
    wait_outcomes(&mut brain);
    let job = seen_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let system = job.messages[0].content.as_str();
    assert!(system.contains("团子"), "系统提示词里要有人设");
    assert!(system.contains("主人爱喝咖啡"), "系统提示词里要有记忆");
    assert!(system.contains("13:00"));
    assert_eq!(job.messages[1].role, Role::User);
    assert!(job.messages[1].content.contains("95 分钟"));
    assert!(job.messages[1].content.contains("回来啦"));
    let names: Vec<_> = job.tools.iter().map(|t| t.function.name.as_str()).collect();
    assert!(names.contains(&"set_reminder"));
}

#[test]
fn chat_carries_the_recent_turns() {
    let (seen_tx, seen_rx) = mpsc::channel::<Vec<Message>>();
    let mut brain = Brain::fake(Memory::default(), move |job| {
        let _ = seen_tx.send(job.messages.clone());
        Err(LlmError::Stream("测试不开网络".into()))
    });
    brain.remember_turn("我叫小徐".into(), "记住啦，小徐。".into());
    assert!(brain.ask(
        &world(),
        LocalTime(0),
        Ask::Chat {
            text: "我是谁".into(),
        }
    ));
    wait_outcomes(&mut brain);
    let messages = seen_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let contents: Vec<_> = messages.iter().map(|m| m.content.as_str()).collect();
    assert_eq!(
        &contents[1..],
        ["我叫小徐", "记住啦，小徐。", "主人对你说：我是谁"]
    );
    assert_eq!(messages[2].role, Role::Assistant);
}

fn world() -> World {
    World::new(
        whisker_core::geom::Point::new(0, 752),
        whisker_core::geom::Point::new(192, 288),
        whisker_core::geom::Rect::new(0, 0, 1920, 1040),
        1,
    )
}

fn reply(content: &str, tools: Vec<whisker_llm::ToolCall>) -> ChatOutcome {
    ChatOutcome {
        content: content.into(),
        tool_calls: tools,
        ..ChatOutcome::default()
    }
}

/// 等应答线程把排着的问题都还回来。
fn wait_outcomes(brain: &mut Brain) -> Vec<Outcome> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut out = Vec::new();
    while brain.pending_count() > 0 {
        assert!(std::time::Instant::now() < deadline, "应答线程没回话");
        out.extend(brain.poll());
        if brain.pending_count() > 0 {
            thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    out
}

#[test]
fn speech_is_one_clean_line() {
    assert_eq!(clean_speech("  “主人回来啦！” \n"), "主人回来啦！");
    assert_eq!(clean_speech("「先去\n喝口水」\t  喵"), "「先去 喝口水」 喵");
    assert_eq!(clean_speech(" \"quoted\" "), "quoted");
    assert_eq!(clean_speech("『喵』"), "喵");
    assert_eq!(clean_speech("\n  \n"), "");
    // 句中的引号是语气，只有成对包住整句的才去掉。
    assert_eq!(clean_speech("他说“好”"), "他说“好”");
    assert_eq!(clean_speech("“好"), "“好");
    // 控制字符去掉，换行并成空格。先断词再去控制字符，两头的字不会粘在一起。
    assert_eq!(clean_speech("起来\r\n走\u{1b}[31m走"), "起来 走[31m走");
    assert_eq!(clean_speech("\u{0}\u{7f}"), "");
}

#[test]
fn history_is_capped_in_length_as_well_as_count() {
    use crate::runtime::MAX_CHAT_CHARS;
    let mut brain = Brain::fake(Memory::default(), |_| unreachable!());
    // 模型回了一篇长的：气泡里只放得下几十个字，历史里也不能整段带着走。
    let long = "喵".repeat(MAX_CHAT_CHARS * 20 + 7);
    brain.remember_turn(long.clone(), long.clone());
    let history = brain.history();
    assert_eq!(history.len(), 2);
    for message in history {
        assert_eq!(message.content.chars().count(), MAX_CHAT_CHARS);
    }
    // 短的原样保留，多的字节数都不多。
    brain.remember_turn("在吗".into(), "在".into());
    assert_eq!(brain.history()[2].content, "在吗");
    assert_eq!(brain.history()[3].content, "在");
}

#[test]
fn speech_that_is_all_quotes_terminates_on_char_boundaries() {
    // 直引号两头一样，整篇都是它也一层层剥到空；奇数个剩一个，单个字不动。
    assert_eq!(clean_speech(&"\"".repeat(10_000)), "");
    assert_eq!(clean_speech(&"\"".repeat(7)), "\"");
    assert_eq!(clean_speech("「"), "「");
    assert_eq!(clean_speech("「」"), "");
    // 开引号连着开引号、闭引号连着闭引号，才是层层包着的，几层一起剥。
    assert_eq!(
        clean_speech(&format!("{}{}", "“".repeat(3_000), "”".repeat(3_000))),
        ""
    );
    assert_eq!(clean_speech("「『喵』」"), "喵");
    // 一开一闭交替排开的只剥最外层，剩下的是反向的，不算成对。朝同一个方向的也不算。
    assert_eq!(clean_speech(&"“”".repeat(3)), "”“”“");
    assert_eq!(clean_speech(&"“".repeat(9999)), "“".repeat(9999));
    assert_eq!(clean_speech("”好“"), "”好“");
    // 引号里夹着空白也算包着整句。
    assert_eq!(clean_speech("“ \n ”"), "");
}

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
            "set_reminder"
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
    // set_reminder 支持 in_minutes / daily_at / every_minutes 三选一，仅 text 必填。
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
        "daily_at",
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
    // 整份清单能序列化成请求体。
    serde_json::to_string(&tools).unwrap();
}

#[test]
fn builtin_tool_names_match_the_runtime_list() {
    // 运行时靠这份名单判断一个工具名调不调得到，两处不一致时 sim-tool 会把自带的工具当成不认识。
    let builtin = tool_defs();
    let names: Vec<_> = builtin.iter().map(|t| t.function.name.as_str()).collect();
    assert_eq!(names, super::super::driver::BUILTIN_TOOLS);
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
        super::super::driver::BUILTIN_TOOLS
    );
    assert_eq!(&names[tool_defs().len()..], ["night-owl__nudge"]);
    let system = job.messages[0].content.as_str();
    assert!(system.contains("夜深了会犯困"), "{system}");
    assert!(system.contains("说话客气"), "{system}");
    // 重载后 mod 没了：工具与人设整份换掉，不残留。
    brain.set_mod_context(Vec::new(), Vec::new());
    assert_eq!(brain.tool_names(), super::super::driver::BUILTIN_TOOLS);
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
