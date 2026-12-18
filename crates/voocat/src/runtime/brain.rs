//! 脑子：把现状交给大模型，决定说什么、做什么，并把结果经 channel 交回主循环。
//! 工具就是猫的能力清单：猫自带一份，mod 登记的由运行时同步进来，大模型自动就会用。
//! 没配大模型时运行时不会创建它。请求在工作线程里发，主循环从不为网络等待。
//! 子模块导航：长期记忆 `memory`、token 用量统计 `token_usage`、内置工具清单 `tools`、日志格式化与脱敏 `trace`、工作线程泳道 `worker`、单元测试 `tests`。

use std::{
    collections::VecDeque,
    sync::mpsc::{self, Receiver, Sender},
    time::Instant,
};
use whisker_core::{mind::Reason, time::LocalTime, world::World};
use whisker_llm::{ChatOutcome, Message, ToolDef, client::LlmError};

#[cfg(test)]
use crate::profile::MAX_MEMORY_NOTES;
#[cfg(test)]
use std::thread;

use super::context::{self, Persona};
use whisker_mod::PersonaExtra;

mod memory;
pub mod token_usage;
mod tools;
mod trace;
mod worker;

pub use memory::{Memory, MemoryTier};
pub use tools::tool_defs;
pub(super) use trace::BrainLog;
#[cfg(test)]
use worker::LaneGuard;
use worker::{Lane, WorkerMsg};

/// 聊天历史最多留这么多条，主人一句、猫一句各算一条。
const HISTORY_CAP: usize = 12;

/// 按字数截到 `cap`，切点落在字边上。
fn truncate_chars(text: String, cap: usize) -> String {
    if text.chars().count() <= cap {
        return text;
    }
    text.chars().take(cap).collect()
}

/// 大模型的话整理成放得进气泡的一句：去掉成对包着整句的引号，换行与多余空白并成一个空格，控制字符去掉。
/// 气泡只有两三行，模型爱加的引号与分段放进去既挤又不像猫在说话。
pub fn clean_speech(raw: &str) -> String {
    let mut text = raw.trim();
    loop {
        let Some(first) = text.chars().next() else {
            break;
        };
        let Some(last) = text.chars().next_back() else {
            break;
        };
        // 只剩一个字就没得剥了。按字节数判断，不每轮数一遍字数：
        // 满篇都是引号的回复要是每轮都数，花的功夫是字数的平方。
        if first.len_utf8() + last.len_utf8() > text.len() {
            break;
        }
        let paired = matches!(
            (first, last),
            ('"', '"')
                | ('\u{201c}', '\u{201d}')
                | ('\u{300c}', '\u{300d}')
                | ('\u{300e}', '\u{300f}')
        );
        if !paired {
            break;
        }
        // 首尾各是完整的一个字，切点都落在字边上。
        text = text[first.len_utf8()..text.len() - last.len_utf8()].trim();
    }
    crate::reminders::clean_text(text)
}

/// 一次提问。
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// 对刚发生的事做反应。规则版的话已经说了，`fallback` 告诉大模型它原本会怎么说，
    /// 它可以换个说法、顺手做点什么，或者觉得没什么好补的。
    React {
        reason: Reason,
        fallback: String,
        ms: u64,
    },
    /// 主人跟猫说话。
    Chat { text: String },
}

/// 提问的结果。
#[derive(Debug)]
pub struct Outcome {
    pub ask: Ask,
    pub result: Result<ChatOutcome, LlmError>,
}

pub(super) struct Job {
    pub(super) id: u64,
    pub(super) messages: Vec<Message>,
    pub(super) tools: Vec<ToolDef>,
}

pub struct Brain {
    chat_tx: Sender<Job>,
    react_tx: Sender<Job>,
    rx: Receiver<WorkerMsg>,
    next_id: u64,
    /// 发出去还没回来的问题及发起时刻（用于计算耗时）。
    pending: Vec<(u64, Ask, Instant)>,
    /// 当前进行中的聊天流式增量缓冲与脏标记。
    chat_preview: Option<(u64, String)>,
    chat_preview_dirty: bool,
    /// 各泳道工作线程是否已退出（含 panic），防止单泳道死亡后 `pending` 永久卡死。
    chat_dead: bool,
    react_dead: bool,
    /// 脱敏后的服务商名、模型名与私有凭据副本（仅用于日志与用量统计，绝不输出凭据）。
    provider_name: String,
    model: String,
    api_key: String,
    /// 待同步到运行日志与调试窗日志区的有界记录队列。
    logs: VecDeque<BrainLog>,
    pub memory: Memory,
    pub persona: Persona,
    /// mod 登记的工具与人设补充。装完与重载后由运行时同步，见 `set_mod_context`。
    mod_tools: Vec<ToolDef>,
    persona_extras: Vec<PersonaExtra>,
    /// 待触发且已启用提醒的有界简要摘要，由运行时在加载/重载时刷新。
    reminders_summary: String,
    history: Vec<Message>,
}

impl Brain {
    /// 把 mod 的工具与人设补充换掉。整份替换，不合并：mod 卸载后它的工具也要跟着从表里走。
    pub fn set_mod_context(&mut self, tools: Vec<ToolDef>, extras: Vec<PersonaExtra>) {
        self.mod_tools = tools;
        self.persona_extras = extras;
    }

    /// 更新注入系统提示词的待触发提醒摘要（空字符串表示当前无有效提醒）。
    pub fn set_reminders_summary(&mut self, summary: String) {
        self.reminders_summary = summary;
    }

    /// 排一次提问。反应与聊天各只许一件在等：大模型慢的时候连来三件事，
    /// 排成一串会让几分钟前的话这时候才冒出来。返回有没有排进去。
    pub fn ask(&mut self, world: &World, local: LocalTime, ask: Ask) -> bool {
        let is_chat = matches!(ask, Ask::Chat { .. });
        if (is_chat && self.chat_dead) || (!is_chat && self.react_dead) {
            return false;
        }
        if self
            .pending
            .iter()
            .any(|(_, p, _)| matches!(p, Ask::Chat { .. }) == is_chat)
        {
            return false;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let mut messages = vec![Message::system(context::system_prompt(
            world,
            &self.memory,
            &self.persona,
            local,
            &self.persona_extras,
            &self.reminders_summary,
        ))];
        match &ask {
            Ask::React {
                reason, fallback, ..
            } => {
                messages.push(Message::user(context::situation(reason, fallback)));
            }
            Ask::Chat { text } => {
                let start = self.history.len().saturating_sub(HISTORY_CAP);
                messages.extend(self.history[start..].iter().cloned());
                messages.push(Message::user(format!("主人对你说：{text}")));
            }
        }
        // 猫自带的在前，mod 的在后，顺序稳定，模型看到的表不随提问变。
        let tools = tool_defs()
            .into_iter()
            .chain(self.mod_tools.iter().cloned())
            .collect();
        let target = if is_chat {
            &self.chat_tx
        } else {
            &self.react_tx
        };
        let sent = target
            .send(Job {
                id,
                messages,
                tools,
            })
            .is_ok();
        if sent {
            self.push_log(trace::format_req(id, &self.model, &ask, &self.api_key));
            self.pending.push((id, ask, Instant::now()));
        } else if is_chat {
            self.chat_dead = true;
        } else {
            self.react_dead = true;
        }
        sent
    }

    fn push_log(&mut self, entry: BrainLog) {
        if self.logs.len() >= trace::LOG_CAP {
            self.logs.pop_front();
        }
        self.logs.push_back(entry);
    }

    /// 取走待同步到运行日志与调试窗日志区的请求/响应记录。
    pub(super) fn take_logs(&mut self) -> Vec<BrainLog> {
        self.logs.drain(..).collect()
    }

    /// 脱敏后的服务商名称（用于 token 用量统计）。
    pub(in crate::runtime) fn provider_name(&self) -> &str {
        &self.provider_name
    }

    /// 脱敏后的模型名称（用于 token 用量统计）。
    pub(in crate::runtime) fn model_name(&self) -> &str {
        &self.model
    }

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
        let cap = super::control::MAX_CHAT_CHARS;
        self.history.push(Message::user(truncate_chars(user, cap)));
        self.history
            .push(Message::assistant(truncate_chars(assistant, cap)));
        while self.history.len() > HISTORY_CAP {
            self.history.remove(0);
        }
    }

    /// 最近的对话，测试用。
    #[cfg(test)]
    pub fn history(&self) -> &[Message] {
        &self.history
    }

    /// 下一次提问会带上的工具名，测试用。
    #[cfg(test)]
    pub fn tool_names(&self) -> Vec<String> {
        tool_defs()
            .iter()
            .chain(self.mod_tools.iter())
            .map(|tool| tool.function.name.clone())
            .collect()
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
}

/// 清洗并脱敏错误文本，避免运行日志回显 API key 或认证凭据。
pub(super) fn format_err(brain: Option<&Brain>, e: &LlmError) -> String {
    let secret = brain.map_or("", |b| b.api_key.as_str());
    trace::sanitize_plain(&e.to_string(), secret, trace::ERR_CAP)
}

/// 清洗并脱敏运行日志中的任意文本（工具调用参数、回包文案等）。
pub(super) fn sanitize_log(brain: Option<&Brain>, raw: &str, cap: usize) -> String {
    let secret = brain.map_or("", |b| b.api_key.as_str());
    trace::sanitize_plain(raw, secret, cap)
}

#[cfg(test)]
mod lane_tests;
#[cfg(test)]
mod memory_tests;
#[cfg(test)]
mod tests;
