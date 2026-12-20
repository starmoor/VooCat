//! 大脑双泳道后台工作线程（聊天与反应）启动、存活守卫与测试用离线假实现。

use std::{
    collections::VecDeque,
    io,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use whisker_llm::{ChatOutcome, Client, Provider, StreamEvent, client::LlmError};

use super::super::context::Persona;
use super::{Brain, Job, Memory, trace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lane {
    Chat,
    React,
}

pub(super) struct LaneGuard {
    pub(super) lane: Lane,
    pub(super) tx: Sender<WorkerMsg>,
}

impl Drop for LaneGuard {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerMsg::Dead(self.lane));
    }
}

pub(super) enum WorkerMsg {
    Delta {
        id: u64,
        text: String,
    },
    Done {
        id: u64,
        result: Result<ChatOutcome, LlmError>,
    },
    Dead(Lane),
}

/// 一次请求怎么得到回复。测试给一个不开网络的假货。
#[cfg(test)]
pub(super) type Responder =
    Box<dyn FnMut(&Job, &mut dyn FnMut(&str)) -> Result<ChatOutcome, LlmError> + Send>;

impl Brain {
    /// 起聊天与反应两条独立工作线程，避免主动聊天被慢速背景反应堵住，并实时推送聊天首字增量。
    pub fn start(
        client: Client,
        provider: Provider,
        memory: Memory,
        persona: Persona,
    ) -> io::Result<Brain> {
        let api_key = provider.api_key.clone();
        let provider_name = trace::sanitize_model(&provider.name, &api_key);
        let model = trace::sanitize_model(&provider.model, &api_key);
        let (chat_tx, chat_rx) = mpsc::channel::<Job>();
        let (react_tx, react_rx) = mpsc::channel::<Job>();
        let (msg_tx, rx) = mpsc::channel::<WorkerMsg>();
        let spawn_lane = |name: &str,
                          lane: Lane,
                          work_rx: Receiver<Job>,
                          stream_text: bool,
                          c: Client,
                          p: Provider,
                          out: Sender<WorkerMsg>|
         -> io::Result<()> {
            thread::Builder::new()
                .name(name.into())
                .spawn(move || {
                    let _guard = LaneGuard {
                        lane,
                        tx: out.clone(),
                    };
                    for job in work_rx {
                        let id = job.id;
                        let result = c.chat(&p, &job.messages, &job.tools, |ev| {
                            if stream_text && let StreamEvent::Text(chunk) = ev {
                                let _ = out.send(WorkerMsg::Delta { id, text: chunk });
                            }
                            true
                        });
                        if out.send(WorkerMsg::Done { id, result }).is_err() {
                            break;
                        }
                    }
                })
                .map(|_| ())
                .map_err(|e| io::Error::other(format!("起大模型工作线程失败：{e}")))
        };
        spawn_lane(
            "voocat-brain-chat",
            Lane::Chat,
            chat_rx,
            true,
            client.clone(),
            provider.clone(),
            msg_tx.clone(),
        )?;
        spawn_lane(
            "voocat-brain-react",
            Lane::React,
            react_rx,
            false,
            client,
            provider,
            msg_tx,
        )?;
        Ok(Brain {
            chat_tx,
            react_tx,
            rx,
            next_id: 1,
            pending: Vec::new(),
            chat_preview: None,
            chat_preview_dirty: false,
            chat_dead: false,
            react_dead: false,
            provider_name,
            model,
            api_key,
            logs: VecDeque::new(),
            memory,
            persona,
            chat_tone: super::super::context::ChatTone::default(),
            mod_tools: Vec::new(),
            persona_extras: Vec::new(),
            reminders_summary: String::new(),
            history: Vec::new(),
        })
    }

    #[cfg(test)]
    pub(super) fn start_with(
        memory: Memory,
        persona: Persona,
        mut respond: Responder,
    ) -> io::Result<Brain> {
        let (tx, work_rx) = mpsc::channel::<Job>();
        let (msg_tx, rx) = mpsc::channel::<WorkerMsg>();
        thread::Builder::new()
            .name("voocat-brain".into())
            .spawn(move || {
                let _chat_guard = LaneGuard {
                    lane: Lane::Chat,
                    tx: msg_tx.clone(),
                };
                let _react_guard = LaneGuard {
                    lane: Lane::React,
                    tx: msg_tx.clone(),
                };
                for job in work_rx {
                    let id = job.id;
                    let mut on_delta = |chunk: &str| {
                        let _ = msg_tx.send(WorkerMsg::Delta {
                            id,
                            text: chunk.to_string(),
                        });
                    };
                    let result = respond(&job, &mut on_delta);
                    if msg_tx.send(WorkerMsg::Done { id, result }).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| io::Error::other(format!("起大模型工作线程失败：{e}")))?;
        Ok(Brain {
            chat_tx: tx.clone(),
            react_tx: tx,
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
            memory,
            persona,
            chat_tone: super::super::context::ChatTone::default(),
            mod_tools: Vec::new(),
            persona_extras: Vec::new(),
            reminders_summary: String::new(),
            history: Vec::new(),
        })
    }

    /// 测试用：应答交给调用方给的函数，不开网络。
    #[cfg(test)]
    pub(in crate::runtime) fn fake(
        memory: Memory,
        mut respond: impl FnMut(&Job) -> Result<ChatOutcome, LlmError> + Send + 'static,
    ) -> Brain {
        Brain::start_with(memory, Persona::default(), Box::new(move |j, _| respond(j)))
            .expect("测试里起线程")
    }

    /// 测试用：支持在应答期间推送流式文本增量。
    #[cfg(test)]
    pub(in crate::runtime) fn fake_streaming(
        memory: Memory,
        respond: impl FnMut(&Job, &mut dyn FnMut(&str)) -> Result<ChatOutcome, LlmError>
        + Send
        + 'static,
    ) -> Brain {
        Brain::start_with(memory, Persona::default(), Box::new(respond)).expect("测试里起线程")
    }

    /// 测试用：指定模型名与待脱敏 API key。
    #[cfg(test)]
    pub(in crate::runtime) fn fake_with_secret(
        model: &str,
        api_key: &str,
        memory: Memory,
        respond: impl FnMut(&Job) -> Result<ChatOutcome, LlmError> + Send + 'static,
    ) -> Brain {
        let mut b = Self::fake(memory, respond);
        b.model = trace::sanitize_model(model, api_key);
        b.api_key = api_key.into();
        b
    }
}
