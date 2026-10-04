//! 脑子：把现状交给大模型，决定说什么、做什么，并把结果经 channel 交回主循环。
//! 工具就是猫的能力清单：猫自带一份，mod 登记的由运行时同步进来，大模型自动就会用。
//! 没配大模型时运行时不会创建它。请求在工作线程里发，主循环从不为网络等待。

use std::{
    io,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

// 记忆条数的上限在档案那边定，写入与读回共用一套。
use crate::profile::MAX_MEMORY_NOTES;
use whisker_core::{mind::Reason, time::LocalTime, world::World};
use whisker_llm::{ChatOutcome, Client, Message, Provider, ToolDef, client::LlmError};

use super::context::{self, Persona};
use whisker_mod::PersonaExtra;

/// 关于主人的长期记忆，存进实例档案。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Memory {
    #[serde(default)]
    pub notes: Vec<String>,
}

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

impl Memory {
    pub fn remember(&mut self, note: &str) {
        let Some(note) = crate::profile::clean_memory_note(note) else {
            return;
        };
        if self.notes.contains(&note) {
            return;
        }
        if self.notes.len() >= MAX_MEMORY_NOTES {
            self.notes.remove(0);
        }
        self.notes.push(note);
    }

    /// 删掉所有含这个词组的记忆。返回删没删到。
    pub fn forget(&mut self, needle: &str) -> bool {
        let before = self.notes.len();
        self.notes.retain(|n| !n.contains(needle));
        self.notes.len() != before
    }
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

struct Done {
    id: u64,
    result: Result<ChatOutcome, LlmError>,
}

pub struct Brain {
    tx: Sender<Job>,
    rx: Receiver<Done>,
    next_id: u64,
    /// 发出去还没回来的问题。
    pending: Vec<(u64, Ask)>,
    /// 工作线程没了。之后排不进任何问题，调用方据此换一句日志。
    dead: bool,
    pub memory: Memory,
    pub persona: Persona,
    /// mod 登记的工具与人设补充。装完与重载后由运行时同步，见 `set_mod_context`。
    mod_tools: Vec<ToolDef>,
    persona_extras: Vec<PersonaExtra>,
    history: Vec<Message>,
}

/// 一次请求怎么得到回复。正式运行是大模型客户端，测试给一个不开网络的假货。
type Responder = Box<dyn FnMut(&Job) -> Result<ChatOutcome, LlmError> + Send>;

impl Brain {
    /// 起工作线程。线程只做网络，不碰内核。起不来把错误交出去，大模型是锦上添花，不该拦住猫。
    pub fn start(
        client: Client,
        provider: Provider,
        memory: Memory,
        persona: Persona,
    ) -> io::Result<Brain> {
        Brain::start_with(
            memory,
            persona,
            Box::new(move |job| {
                // 回调返回 true 表示不取消；取消由主循环决定要不要用结果。
                client.chat(&provider, &job.messages, &job.tools, |_| true)
            }),
        )
    }

    fn start_with(memory: Memory, persona: Persona, mut respond: Responder) -> io::Result<Brain> {
        let (tx, work_rx) = mpsc::channel::<Job>();
        let (done_tx, rx) = mpsc::channel::<Done>();
        thread::Builder::new()
            .name("voocat-brain".into())
            .spawn(move || {
                for job in work_rx {
                    let id = job.id;
                    let result = respond(&job);
                    if done_tx.send(Done { id, result }).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| io::Error::other(format!("起大模型工作线程失败：{e}")))?;
        Ok(Brain {
            tx,
            rx,
            next_id: 1,
            pending: Vec::new(),
            dead: false,
            memory,
            persona,
            mod_tools: Vec::new(),
            persona_extras: Vec::new(),
            history: Vec::new(),
        })
    }

    /// 把 mod 的工具与人设补充换掉。整份替换，不合并：mod 卸载后它的工具也要跟着从表里走。
    pub fn set_mod_context(&mut self, tools: Vec<ToolDef>, extras: Vec<PersonaExtra>) {
        self.mod_tools = tools;
        self.persona_extras = extras;
    }

    /// 排一次提问。反应与聊天各只许一件在等：大模型慢的时候连来三件事，
    /// 排成一串会让几分钟前的话这时候才冒出来。返回有没有排进去。
    pub fn ask(&mut self, world: &World, local: LocalTime, ask: Ask) -> bool {
        if self.dead {
            return false;
        }
        let is_chat = matches!(ask, Ask::Chat { .. });
        if self
            .pending
            .iter()
            .any(|(_, p)| matches!(p, Ask::Chat { .. }) == is_chat)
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
        let sent = self
            .tx
            .send(Job {
                id,
                messages,
                tools,
            })
            .is_ok();
        if sent {
            self.pending.push((id, ask));
        } else {
            self.dead = true;
        }
        sent
    }

    /// 工作线程还在不在。没了之后 `ask` 一律排不进去。
    pub fn is_dead(&self) -> bool {
        self.dead
    }

    /// 取走已经回来的结果。主循环每拍调一次。
    pub fn poll(&mut self) -> Vec<Outcome> {
        let mut out = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(done) => {
                    let Some(index) = self.pending.iter().position(|(id, _)| *id == done.id) else {
                        continue;
                    };
                    let (_, ask) = self.pending.swap_remove(index);
                    out.push(Outcome {
                        ask,
                        result: done.result,
                    });
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.dead = true;
                    // 回话的通道断了，说明工作线程没了，比如请求里崩了。排着的问题永远等不到回话，
                    // 交一回失败出去：主循环记日志，位子也腾出来，不然猫从此不再问大模型，还查不出原因。
                    let dead = || LlmError::Transport("大模型工作线程没了".into());
                    out.extend(self.pending.drain(..).map(|(_, ask)| Outcome {
                        ask,
                        result: Err(dead()),
                    }));
                    break;
                }
            }
        }
        out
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

    /// 测试用：应答交给调用方给的函数，不开网络。
    #[cfg(test)]
    pub(super) fn fake(
        memory: Memory,
        respond: impl FnMut(&Job) -> Result<ChatOutcome, LlmError> + Send + 'static,
    ) -> Brain {
        Brain::start_with(memory, Persona::default(), Box::new(respond)).expect("测试里起线程")
    }
}

/// 猫自带的能力清单。描述写清楚什么时候用，大模型靠它决定调不调。
/// 名单要与运行时的 `BUILTIN_TOOLS` 一致，有测试盯着。mod 登记的工具由运行时另行同步进脑子。
pub fn tool_defs() -> Vec<ToolDef> {
    vec![
        ToolDef::function(
            "stretch",
            "伸一个懒腰。提醒主人起来活动时顺便做，自己舒服时也可以做。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "pounce",
            "朝鼠标方向扑一下。调皮、兴奋或者想逗主人的时候用。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "drink",
            "自己去喝一口水。提醒主人喝水时顺便自己也喝，口渴时也用。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "eat",
            "自己去吃一口。饿的时候用。",
            serde_json::json!({"type": "object", "properties": {}}),
        ),
        ToolDef::function(
            "remember",
            "记下关于主人的一件事，以后每次思考都会记得。只记观察到的、有用的事实，一句话。",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "note": {"type": "string", "description": "要记住的事，一句话，比如“主人中午常吃外卖”"}
                },
                "required": ["note"]
            }),
        ),
        ToolDef::function(
            "forget",
            "忘掉所有含某个词组的记忆。主人让你忘掉什么时用。",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "needle": {"type": "string", "description": "词组，记忆里含它的都会被忘掉"}
                },
                "required": ["needle"]
            }),
        ),
        ToolDef::function(
            "set_reminder",
            "给主人加一条定时提醒，到点你会替主人记着。主人让你提醒他什么时用。",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "到点要说的话"},
                    "every_minutes": {"type": "integer", "description": "每隔多少分钟提醒一次"},
                    "from": {"type": "string", "description": "只在某个时段提醒时的起点，形如 9:00；不限就不填"},
                    "to": {"type": "string", "description": "时段的终点，形如 18:00；要和 from 一起给"}
                },
                "required": ["text", "every_minutes"]
            }),
        ),
    ]
}

#[cfg(test)]
mod tests;
