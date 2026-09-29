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
        let is_chat = matches!(ask, Ask::Chat { .. });
        if self
            .pending
            .iter()
            .any(|(_, p)| matches!(p, Ask::Chat { .. }) == is_chat)
        {
            return false;
        }
        let id = self.next_id;
        self.next_id += 1;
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
mod cases {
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
}
