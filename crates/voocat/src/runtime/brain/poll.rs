//! 大脑的回包轮询、聊天流式预览累积、泳道异常回收与对话历史记录。

use std::sync::mpsc;

use whisker_llm::{Message, client::LlmError};

use super::{
    Ask, Brain, HISTORY_CAP, Lane, Outcome, WorkerMsg, clean_speech, trace, truncate_chars,
};

impl Brain {
    /// 是否全部工作线程都已退出。
    pub fn is_dead(&self) -> bool {
        self.chat_dead && self.react_dead
    }

    /// 是否有正在进行中的主动聊天请求（不含后台反应）。
    pub fn has_pending_chat(&self) -> bool {
        self.pending
            .iter()
            .any(|(_, a, _)| matches!(a, Ask::Chat { .. }))
    }

    /// 若有新到达的聊天流式片段，返回整理后的最新预览文本。
    pub fn take_chat_preview(&mut self) -> Option<String> {
        if !self.chat_preview_dirty {
            return None;
        }
        self.chat_preview_dirty = false;
        let (_, raw) = self.chat_preview.as_ref()?;
        let cleaned = clean_speech(raw);
        (!cleaned.is_empty()).then_some(cleaned)
    }

    /// 取走已经回来的结果并累积聊天流式预览。主循环每拍调一次。
    pub fn poll(&mut self) -> Vec<Outcome> {
        let mut out = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(WorkerMsg::Delta { id, text }) => {
                    if self
                        .pending
                        .iter()
                        .any(|(pid, a, _)| *pid == id && matches!(a, Ask::Chat { .. }))
                    {
                        match &mut self.chat_preview {
                            Some((pid, buf)) if *pid == id => buf.push_str(&text),
                            slot => *slot = Some((id, text)),
                        }
                        self.chat_preview_dirty = true;
                    }
                }
                Ok(WorkerMsg::Done { id, result }) => {
                    if self
                        .chat_preview
                        .as_ref()
                        .is_some_and(|(pid, _)| *pid == id)
                    {
                        self.chat_preview = None;
                        self.chat_preview_dirty = false;
                    }
                    let Some(index) = self.pending.iter().position(|(pid, _, _)| *pid == id) else {
                        continue;
                    };
                    let (_, ask, started) = self.pending.swap_remove(index);
                    self.push_log(trace::format_resp(
                        id,
                        &self.model,
                        &ask,
                        started.elapsed().as_millis(),
                        &result,
                        &self.api_key,
                    ));
                    out.push(Outcome { ask, result });
                }
                Ok(WorkerMsg::Dead(lane)) => self.drain_dead_lane(lane, &mut out),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.drain_dead_lane(Lane::Chat, &mut out);
                    self.drain_dead_lane(Lane::React, &mut out);
                    break;
                }
            }
        }
        out
    }

    fn drain_dead_lane(&mut self, lane: Lane, out: &mut Vec<Outcome>) {
        let is_chat = lane == Lane::Chat;
        if is_chat {
            self.chat_dead = true;
            self.chat_preview = None;
            self.chat_preview_dirty = false;
        } else {
            self.react_dead = true;
        }
        let mut i = 0;
        while i < self.pending.len() {
            if matches!(self.pending[i].1, Ask::Chat { .. }) == is_chat {
                let (id, ask, started) = self.pending.swap_remove(i);
                let result = Err(LlmError::Transport("大模型工作线程没了".into()));
                self.push_log(trace::format_resp(
                    id,
                    &self.model,
                    &ask,
                    started.elapsed().as_millis(),
                    &result,
                    &self.api_key,
                ));
                out.push(Outcome { ask, result });
            } else {
                i += 1;
            }
        }
    }

    /// 记下一轮对话，下次聊天时带上。两边都按主人那句话的上限截：条数有上限而字数没有的话，
    /// 模型哪次回了长篇，后面每一轮都要把它整段带出去。主人的那句进管道前已经拦在同一处，这里只是对称。
    pub fn remember_turn(&mut self, user: String, assistant: String) {
        let cap = crate::runtime::control::MAX_CHAT_CHARS;
        self.history.push(Message::user(truncate_chars(user, cap)));
        self.history
            .push(Message::assistant(truncate_chars(assistant, cap)));
        while self.history.len() > HISTORY_CAP {
            self.history.remove(0);
        }
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
}
