//! 宿主接口：mod 眼里的 `voocat` 表，登记类仅在 init.lua 有效，动作类逐个查权限。
//! 交出的意图先攒着，回调平安跑完才交给运行时，中途出错就全丢。

use std::{cell::RefCell, io, rc::Rc};

use crate::{
    intent::{Action, Intent, SpeechKindTag, normalize_micro_id},
    kv::KvStore,
    manifest::Permission,
    sandbox::{from_json, to_json},
    tool::{MAX_INTENTS_PER_CALL, spec_from_value},
};
use mlua::{Error as LuaError, Function, Lua, Table, Value};

/// 钩子的名字。`speech` 是猫要说话之前，`signal` 是内核交出一条值得反应的信号。
pub const HOOKS: &[&str] = &["speech", "signal"];
/// 定时器间隔的范围，分钟。
const TIMER_MIN_MINUTES: u64 = 1;
const TIMER_MAX_MINUTES: u64 = 24 * 60;
/// 一个 mod 最多登记多少。登记类的都在 init.lua 里跑，不花回调的预算，每一项却都是之后主循环一拍要跑的量：
/// 登记十万个定时器，到点时一拍里就是十万次回调。人设那项进的是每次提问的提示词。
pub const MAX_TOOLS: usize = 16;
pub const MAX_HOOKS_PER_EVENT: usize = 8;
pub const MAX_TIMERS: usize = 8;
pub const MAX_PERSONA: usize = 4;

pub struct Timer {
    pub minutes: u64,
    /// 下次该跑的单调毫秒。定时器量的是间隔，不看墙钟：系统时间被调过、跨时区都不该让它提前或迟到。
    pub next_at_ms: u64,
    pub function: Function,
}

/// mod 往系统提示词里加的话。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct PersonaExtra {
    pub traits: String,
    pub style: String,
}

impl PersonaExtra {
    pub fn is_empty(&self) -> bool {
        self.traits.is_empty() && self.style.is_empty()
    }
}

/// init.lua 登记下来的东西。函数在各自的沙箱里，出了这个模块没法复制。
#[derive(Default)]
pub struct Registration {
    pub tools: Vec<(crate::tool::ToolSpec, Function)>,
    pub on_speech: Vec<Function>,
    pub on_signal: Vec<Function>,
    pub timers: Vec<Timer>,
    pub persona: Vec<PersonaExtra>,
    /// 形象配色，R6b 用。
    pub look: Option<serde_json::Value>,
}

/// 一次回调的进出项。`registering` 为真时是 init.lua 在跑，只许登记不许做事。
#[derive(Default)]
pub struct Session {
    pub registering: bool,
    pub intents: Vec<Intent>,
}

/// 读一个素材文件。宿主给每个 mod 配一个，只认它自己目录下的文件。
pub type AssetReader = Rc<dyn Fn(&str) -> io::Result<Vec<u8>>>;

/// 运行时提供给沙箱的函数。沙箱不知道它们从哪来，测试给假的。
pub struct HostFns {
    pub state: Rc<dyn Fn() -> serde_json::Value>,
    /// 进程内的单调毫秒，`voocat.every` 登记时拿它算下次到点的时刻。
    pub now_ms: Rc<dyn Fn() -> u64>,
}

/// 装完接口后留给运行时的两个把手：取登记结果，开关登记期。
pub struct ModState {
    pub session: Rc<RefCell<Session>>,
    pub registration: Rc<RefCell<Registration>>,
}

struct Shared {
    permissions: Vec<Permission>,
    session: Rc<RefCell<Session>>,
    registration: Rc<RefCell<Registration>>,
    host: Rc<HostFns>,
    /// 读这个 mod 自己目录下的素材。
    read_asset: AssetReader,
    /// 该 mod 专属的私有持久化 KV 存储。
    kv: Rc<RefCell<KvStore>>,
}

impl Shared {
    fn permit(&self, permission: Permission) -> Result<(), LuaError> {
        if self.permissions.contains(&permission) {
            return Ok(());
        }
        Err(LuaError::RuntimeError(format!(
            "越权：mod.toml 的 permissions 里没有 {}",
            permission_name(permission)
        )))
    }

    /// 动作类函数的门槛：登记期不许做事，之后逐个查权限。
    fn begin(&self, permission: Permission) -> Result<(), LuaError> {
        if self.session.borrow().registering {
            return Err(LuaError::RuntimeError(
                "init.lua 里只能登记，做事要放在工具或钩子的函数里".into(),
            ));
        }
        self.permit(permission)
    }

    fn push(&self, intent: Intent) -> Result<(), LuaError> {
        let mut session = self.session.borrow_mut();
        if session.intents.len() >= MAX_INTENTS_PER_CALL {
            return Err(LuaError::RuntimeError(format!(
                "一次回调最多交出 {MAX_INTENTS_PER_CALL} 件事"
            )));
        }
        session.intents.push(intent);
        Ok(())
    }

    /// 登记到上限了就拒，报错里说清是哪一项、上限多少。
    fn room(&self, what: &str, have: usize, limit: usize) -> Result<(), LuaError> {
        if have >= limit {
            return Err(LuaError::RuntimeError(format!(
                "{what} 最多登记 {limit} 个"
            )));
        }
        Ok(())
    }

    fn during_init(&self, what: &str) -> Result<(), LuaError> {
        if self.session.borrow().registering {
            return Ok(());
        }
        Err(LuaError::RuntimeError(format!(
            "{what} 只能在 init.lua 里登记，别在回调里调"
        )))
    }
}

fn permission_name(permission: Permission) -> &'static str {
    match permission {
        Permission::Speak => "speak",
        Permission::Act => "act",
        Permission::Reminders => "reminders",
        Permission::Memory => "memory",
        Permission::State => "state",
        Permission::Assets => "assets",
        Permission::Appearance => "appearance",
    }
}

/// 往沙箱里装 `voocat` 表。
pub fn install(
    lua: &Lua,
    permissions: Vec<Permission>,
    host: Rc<HostFns>,
    read_asset: AssetReader,
    kv: Rc<RefCell<KvStore>>,
) -> Result<ModState, LuaError> {
    let session = Rc::new(RefCell::new(Session {
        registering: true,
        intents: Vec::new(),
    }));
    let registration = Rc::new(RefCell::new(Registration::default()));
    let shared = Rc::new(Shared {
        permissions,
        session: Rc::clone(&session),
        registration: Rc::clone(&registration),
        host: Rc::clone(&host),
        read_asset,
        kv,
    });
    let api = lua.create_table()?;
    api.raw_set(
        "tool",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |lua, table: Table| {
                shared.during_init("voocat.tool")?;
                let run: Function = table
                    .get("run")
                    .map_err(|_| LuaError::RuntimeError("voocat.tool 要给 run 函数".into()))?;
                let json = serde_json::json!({
                    "name": field_json(lua, &table, "name")?,
                    "description": field_json(lua, &table, "description")?,
                    "parameters": field_json(lua, &table, "parameters")?,
                });
                let spec = spec_from_value(&json).map_err(LuaError::RuntimeError)?;
                let mut reg = shared.registration.borrow_mut();
                shared.room("voocat.tool", reg.tools.len(), MAX_TOOLS)?;
                let taken = reg
                    .tools
                    .iter()
                    .any(|(existing, _)| existing.name == spec.name);
                if taken {
                    return Err(LuaError::RuntimeError(format!(
                        "工具 {} 登记了两遍",
                        spec.name
                    )));
                }
                reg.tools.push((spec, run));
                Ok(())
            }
        })?,
    )?;
    api.raw_set(
        "on",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |_, (event, function): (String, Function)| {
                shared.during_init("voocat.on")?;
                if !HOOKS.contains(&event.as_str()) {
                    return Err(LuaError::RuntimeError(format!(
                        "voocat.on 不认识事件 {event:?}，可用：{}",
                        HOOKS.join("、")
                    )));
                }
                let mut reg = shared.registration.borrow_mut();
                if event == "speech" {
                    shared.room(
                        "voocat.on(\"speech\")",
                        reg.on_speech.len(),
                        MAX_HOOKS_PER_EVENT,
                    )?;
                    reg.on_speech.push(function);
                } else {
                    shared.room(
                        "voocat.on(\"signal\")",
                        reg.on_signal.len(),
                        MAX_HOOKS_PER_EVENT,
                    )?;
                    reg.on_signal.push(function);
                }
                Ok(())
            }
        })?,
    )?;
    api.raw_set(
        "every",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |_, (minutes, function): (u64, Function)| {
                shared.during_init("voocat.every")?;
                if !(TIMER_MIN_MINUTES..=TIMER_MAX_MINUTES).contains(&minutes) {
                    return Err(LuaError::RuntimeError(format!(
                        "voocat.every 的分钟数要在 {TIMER_MIN_MINUTES} 到 {TIMER_MAX_MINUTES} 之间"
                    )));
                }
                let now = (shared.host.now_ms)();
                let period = minutes * 60_000;
                let mut timers = shared.registration.borrow_mut();
                shared.room("voocat.every", timers.timers.len(), MAX_TIMERS)?;
                timers.timers.push(Timer {
                    minutes,
                    next_at_ms: now.saturating_add(period),
                    function,
                });
                Ok(())
            }
        })?,
    )?;
    api.raw_set(
        "persona",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |lua, table: Table| {
                shared.during_init("voocat.persona")?;
                let json = to_json(lua, Value::Table(table))?;
                let text = |key: &str| -> Result<String, LuaError> {
                    let value = json
                        .get(key)
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    if value.chars().count() > 200 {
                        return Err(LuaError::RuntimeError(format!(
                            "voocat.persona 的 {key} 最多 200 个字"
                        )));
                    }
                    Ok(value)
                };
                let extra = PersonaExtra {
                    traits: text("traits")?,
                    style: text("style")?,
                };
                if extra.is_empty() {
                    return Err(LuaError::RuntimeError(
                        "voocat.persona 至少给 traits 或 style".into(),
                    ));
                }
                shared.room(
                    "voocat.persona",
                    shared.registration.borrow().persona.len(),
                    MAX_PERSONA,
                )?;
                shared.registration.borrow_mut().persona.push(extra);
                Ok(())
            }
        })?,
    )?;
    api.raw_set(
        "look",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |lua, table: Table| {
                shared.during_init("voocat.look")?;
                shared.permit(Permission::Appearance)?;
                let json = to_json(lua, Value::Table(table))?;
                shared.registration.borrow_mut().look = Some(json);
                Ok(())
            }
        })?,
    )?;
    api.raw_set(
        "say",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |_, (text, kind): (String, Option<String>)| {
                shared.begin(Permission::Speak)?;
                let text = text.trim();
                if text.is_empty() || text.chars().count() > 200 {
                    return Err(LuaError::RuntimeError(
                        "voocat.say 的话要有内容，最多 200 个字".into(),
                    ));
                }
                match kind {
                    None => shared.push(Intent::Say {
                        text: text.to_string(),
                    }),
                    Some(raw_kind) => {
                        let kind = SpeechKindTag::parse(&raw_kind).ok_or_else(|| {
                            LuaError::RuntimeError(format!(
                                "voocat.say 不认识气泡档位 {raw_kind:?}，可用 passive、interactive、ack"
                            ))
                        })?;
                        shared.push(Intent::SayWithKind {
                            text: text.to_string(),
                            kind,
                        })
                    }
                }
            }
        })?,
    )?;
    api.raw_set(
        "act",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |_, name: String| {
                shared.begin(Permission::Act)?;
                let action = Action::parse(name.trim()).ok_or_else(|| {
                    LuaError::RuntimeError(format!(
                        "voocat.act 不认识 {name:?}，可用 stretch、pounce、drink、eat"
                    ))
                })?;
                shared.push(Intent::Act { action })
            }
        })?,
    )?;
    api.raw_set(
        "micro",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |_, name: String| {
                shared.begin(Permission::Act)?;
                let id = normalize_micro_id(&name).ok_or_else(|| {
                    LuaError::RuntimeError(format!(
                        "voocat.micro 不认识微动作 {name:?}，请使用内置微动作白名单"
                    ))
                })?;
                shared.push(Intent::Micro { id: id.to_string() })
            }
        })?,
    )?;
    api.raw_set(
        "set_reminder",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |lua, table: Table| {
                shared.begin(Permission::Reminders)?;
                let json = to_json(lua, Value::Table(table))?;
                shared.push(reminder_from_json(&json)?)
            }
        })?,
    )?;
    api.raw_set(
        "remember",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |_, note: String| {
                shared.begin(Permission::Memory)?;
                let note = note.trim();
                if note.is_empty() || note.chars().count() > 200 {
                    return Err(LuaError::RuntimeError(
                        "voocat.remember 要记的事要有内容，最多 200 个字".into(),
                    ));
                }
                shared.push(Intent::Remember {
                    note: note.to_string(),
                })
            }
        })?,
    )?;
    api.raw_set(
        "state",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |lua, ()| {
                shared.begin(Permission::State)?;
                from_json(lua, &(shared.host.state)())
            }
        })?,
    )?;
    api.raw_set(
        "read",
        lua.create_function({
            let shared = Rc::clone(&shared);
            move |lua, name: String| {
                shared.begin(Permission::Assets)?;
                let bytes = (shared.read_asset)(name.trim())
                    .map_err(|e| LuaError::RuntimeError(format!("voocat.read {}", e)))?;
                lua.create_string(&bytes)
            }
        })?,
    )?;
    api.raw_set("kv", build_kv_table(lua, Rc::clone(&shared.kv))?)?;
    lua.globals().raw_set("voocat", api)?;
    Ok(ModState {
        session,
        registration,
    })
}

fn build_kv_table(lua: &Lua, kv: Rc<RefCell<KvStore>>) -> Result<Table, LuaError> {
    let tbl = lua.create_table()?;
    tbl.raw_set(
        "get",
        lua.create_function({
            let kv = Rc::clone(&kv);
            move |_, key: String| {
                kv.borrow()
                    .get(&key)
                    .map(|opt| opt.map(str::to_string))
                    .map_err(LuaError::RuntimeError)
            }
        })?,
    )?;
    tbl.raw_set(
        "set",
        lua.create_function({
            let kv = Rc::clone(&kv);
            move |_, (key, value): (String, String)| {
                kv.borrow_mut()
                    .set(&key, &value)
                    .map_err(LuaError::RuntimeError)
            }
        })?,
    )?;
    tbl.raw_set(
        "delete",
        lua.create_function({
            let kv = Rc::clone(&kv);
            move |_, key: String| kv.borrow_mut().delete(&key).map_err(LuaError::RuntimeError)
        })?,
    )?;
    tbl.raw_set(
        "keys",
        lua.create_function({
            let kv = Rc::clone(&kv);
            move |lua, ()| {
                let keys = kv.borrow().keys();
                let out = lua.create_table()?;
                for (i, k) in keys.into_iter().enumerate() {
                    out.raw_set(i + 1, k)?;
                }
                Ok(out)
            }
        })?,
    )?;
    Ok(tbl)
}

/// 表里一个字段的 JSON 值，没写就是 null。
fn field_json(lua: &Lua, table: &Table, key: &str) -> Result<serde_json::Value, LuaError> {
    match table.get::<Value>(key)? {
        Value::Nil => Ok(serde_json::Value::Null),
        value => to_json(lua, value),
    }
}

/// `{"text": 话, "every_minutes": 分钟, "from": "9:00", "to": "18:00"}` 转成意图。字段错了说清是哪个。
fn reminder_from_json(json: &serde_json::Value) -> Result<Intent, LuaError> {
    let bad = |message: &str| LuaError::RuntimeError(format!("voocat.set_reminder {message}"));
    let text = json
        .get("text")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| bad("要给 text"))?;
    if text.chars().count() > 80 {
        return Err(bad("的话最多 80 个字"));
    }
    let minutes = json
        .get("every_minutes")
        .and_then(serde_json::Value::as_u64)
        .filter(|m| (5..=1440).contains(m))
        .ok_or_else(|| bad("的 every_minutes 要在 5 到 1440 之间"))?;
    let clock = |key: &str| -> Result<Option<u32>, LuaError> {
        match json.get(key).and_then(serde_json::Value::as_str) {
            None => Ok(None),
            Some(text) => parse_clock(text.trim())
                .map(Some)
                .ok_or_else(|| bad(&format!("的 {key} 不是 9:00 这样的时间"))),
        }
    };
    let from = clock("from")?;
    let to = clock("to")?;
    if from.is_some() != to.is_some() {
        return Err(bad("的 from 与 to 要一起给"));
    }
    Ok(Intent::SetReminder {
        text: text.to_string(),
        every_minutes: minutes,
        from,
        to,
    })
}

/// `9:05` 换成自零点起的秒数。只认 24 小时制。
fn parse_clock(text: &str) -> Option<u32> {
    let (hours, minutes) = text.split_once(':')?;
    if hours.is_empty() || hours.len() > 2 || minutes.len() != 2 {
        return None;
    }
    let hours: u32 = hours.parse().ok()?;
    let minutes: u32 = minutes.parse().ok()?;
    (hours < 24 && minutes < 60).then_some(hours * 3600 + minutes * 60)
}
