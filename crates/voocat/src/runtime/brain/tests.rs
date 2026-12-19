//! 脑子的单元测试：记忆、同类只排一件、死了的工作线程与请求内容。
//! 子模块导航：工具表、流式预览与日志脱敏 `trace_and_tools`，台词清洗与历史上限 `speech_and_history`。

use super::*;
use whisker_core::mind::Back;
use whisker_llm::Role;

mod speech_and_history;
mod trace_and_tools;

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
    assert!(names.contains(&"list_reminders"));
    assert!(names.contains(&"cancel_reminder"));
    assert!(!system.contains("当前有效提醒"), "{system}");

    brain.set_reminders_summary("- [r1] 工作日 09:30 站会".into());
    assert!(brain.ask(
        &world(),
        LocalTime(13 * 3600),
        Ask::Chat {
            text: "有哪些提醒".into()
        }
    ));
    wait_outcomes(&mut brain);
    let job2 = seen_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let system2 = job2.messages[0].content.as_str();
    assert!(
        system2.contains("## 当前有效提醒\n- [r1] 工作日 09:30 站会"),
        "{system2}"
    );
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
