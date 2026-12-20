//! 双泳道单线程 panic 隔离与 `pending` 清理回归测试。

use std::{
    collections::VecDeque,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use whisker_core::{mind::Reason, time::LocalTime, world::World};
use whisker_llm::{ChatOutcome, client::LlmError};

use super::{Ask, Brain, Job, Lane, LaneGuard, Memory, Persona, WorkerMsg};

fn dual_brain(
    mut on_chat: impl FnMut(&Job) -> Result<ChatOutcome, LlmError> + Send + 'static,
    mut on_react: impl FnMut(&Job) -> Result<ChatOutcome, LlmError> + Send + 'static,
) -> Brain {
    let (chat_tx, chat_rx) = mpsc::channel::<Job>();
    let (react_tx, react_rx) = mpsc::channel::<Job>();
    let (msg_tx, rx) = mpsc::channel::<WorkerMsg>();
    let tx_c = msg_tx.clone();
    thread::spawn(move || {
        let _g = LaneGuard {
            lane: Lane::Chat,
            tx: tx_c.clone(),
        };
        for job in chat_rx {
            let res = on_chat(&job);
            if tx_c
                .send(WorkerMsg::Done {
                    id: job.id,
                    result: res,
                })
                .is_err()
            {
                break;
            }
        }
    });
    thread::spawn(move || {
        let _g = LaneGuard {
            lane: Lane::React,
            tx: msg_tx.clone(),
        };
        for job in react_rx {
            let res = on_react(&job);
            if msg_tx
                .send(WorkerMsg::Done {
                    id: job.id,
                    result: res,
                })
                .is_err()
            {
                break;
            }
        }
    });
    Brain {
        chat_tx,
        react_tx,
        rx,
        next_id: 1,
        pending: Vec::new(),
        chat_preview: None,
        chat_preview_dirty: false,
        chat_dead: false,
        react_dead: false,
        provider_name: "test".into(),
        model: "test".into(),
        api_key: String::new(),
        logs: VecDeque::new(),
        memory: Memory::default(),
        persona: Persona::default(),
        chat_tone: super::context::ChatTone::default(),
        mod_tools: Vec::new(),
        persona_extras: Vec::new(),
        reminders_summary: String::new(),
        history: Vec::new(),
    }
}

#[test]
fn chat_lane_panic_drains_chat_pending_without_killing_react_lane() {
    let mut brain = dual_brain(
        |_| panic!("simulated chat lane panic"),
        |_| {
            Ok(ChatOutcome {
                content: "react ok".into(),
                ..ChatOutcome::default()
            })
        },
    );
    let world = World::new(
        whisker_core::geom::Point::new(100, 100),
        whisker_core::geom::Point::new(192, 192),
        whisker_core::geom::Rect::new(0, 0, 1920, 1040),
        1,
    );
    let local = LocalTime(9 * 3600);
    assert!(brain.ask(&world, local, Ask::Chat { text: "hi".into() }));
    assert!(brain.has_pending_chat());

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut got_err = false;
    while Instant::now() < deadline {
        for out in brain.poll() {
            if matches!(out.ask, Ask::Chat { .. }) {
                assert!(out.result.is_err());
                got_err = true;
            }
        }
        if got_err {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(got_err, "chat 泳道 panic 后 pending 不应永久卡死");
    assert!(!brain.has_pending_chat());
    assert_eq!(brain.pending_count(), 0);
    assert!(!brain.is_dead(), "react 泳道仍存活");
    assert!(!brain.ask(
        &world,
        local,
        Ask::Chat {
            text: "again".into()
        }
    ));

    assert!(brain.ask(
        &world,
        local,
        Ask::React {
            reason: Reason::Water,
            fallback: "喝水".into(),
            ms: 5000,
        },
    ));
    let mut got_react = false;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        for out in brain.poll() {
            if matches!(out.ask, Ask::React { .. }) {
                assert_eq!(out.result.unwrap().content, "react ok");
                got_react = true;
            }
        }
        if got_react {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(got_react, "react 泳道应继续正常工作");
}
