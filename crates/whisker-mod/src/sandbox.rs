//! Lua 沙箱：白名单标准库、指令预算、墙钟上限。一个 mod 一个实例，全局表互相看不见。
//! 不放 coroutine：指令预算的 hook 按线程挂，mod 自己开协程就绕过去了。

use std::{
    cell::Cell,
    collections::HashSet,
    rc::Rc,
    time::{Duration, Instant},
};

use mlua::{
    Error as LuaError, Function, HookTriggers, Lua, LuaOptions, MultiValue, StdLib, Table, Value,
    VmState, debug::DebugEvent,
};
use serde_json::{Map, Value as Json};

use crate::{manifest::Budget, pattern_fns as fns};

/// 每这么多条指令查一次预算。原来是一万：`..` 把一条越接越长的串接下去，每轮只算几条指令，
/// 一万条里能塞两千多轮，每轮拷一兆多，两次查表之间就欠下秒级的时间。
/// 查得勤几乎白送：2026-12-15 实测，挂钩子本身的固定开销与这个数无关，见 `a_hook_costs_a_fixed_share_of_lua_time_not_a_fee_per_tick`。
const TICK_INSTRUCTIONS: u32 = 1_000;
/// 指令预算用完时 Lua 报错里的话。运行时靠它区分“mod 写错了”与“mod 跑飞了”。
pub const BUDGET_MESSAGE: &str = "指令预算用完，这次回调作废";
/// 一次回调跑太久时报错里的话。
pub const TIME_MESSAGE: &str = "回调跑超过 100 毫秒，这次回调作废";
/// 一次回调最多跑这么久。指令预算数不到 C 函数：排一张大表、复制一条长串各只算几条指令，
/// 在循环里反复调就能在预算之内占住主循环几分钟。
const CALLBACK_TIME_LIMIT: Duration = Duration::from_millis(100);
/// 表转 JSON 时的嵌套上限。
const MAX_JSON_DEPTH: usize = 64;
/// 表转 JSON 时展开后的最大节点总数，防共享 DAG（如 `t = {t, t}`）或超大表指数级膨胀。
const MAX_JSON_NODES: usize = 4_096;
/// 表转 JSON 时的字符串与键总字节硬上限（与 `MEMORY_LIMIT_KEY` 取较小值）。
const MAX_JSON_BYTES: usize = 256 * 1024;
/// 内存上限记在注册表的这个键下面。Rust 这边自己攒缓冲的函数靠它定上限，结果比 Lua 的上限还大，在 Lua 里也成不了串。
pub(crate) const MEMORY_LIMIT_KEY: &str = "voocat_memory_limit";

/// 表转 JSON 的节点与字节预算，在递归与遍历期间实时扣减。
struct JsonBudget {
    nodes_left: usize,
    bytes_left: usize,
}

impl JsonBudget {
    fn for_lua(lua: &Lua) -> Self {
        let mem_cap = lua
            .named_registry_value::<mlua::Integer>(MEMORY_LIMIT_KEY)
            .ok()
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(MAX_JSON_BYTES);
        Self {
            nodes_left: MAX_JSON_NODES,
            bytes_left: mem_cap.min(MAX_JSON_BYTES),
        }
    }

    fn take_node(&mut self) -> Result<(), LuaError> {
        if self.nodes_left == 0 {
            return Err(bad(format!("元素总数超过 {MAX_JSON_NODES} 个")));
        }
        self.nodes_left -= 1;
        Ok(())
    }

    fn take_bytes(&mut self, len: usize) -> Result<(), LuaError> {
        match self.bytes_left.checked_sub(len) {
            Some(left) => {
                self.bytes_left = left;
                Ok(())
            }
            None => Err(bad("字符串与键总字节数超出预算")),
        }
    }
}
/// 内存上限的范围，与清单的夹取一致。
const MIN_MEMORY_MB: u64 = 1;
const MAX_MEMORY_MB: u64 = 32;

/// 一次回调的预算，hook 与包过的 `pcall` 共用一份。
struct Allowance {
    /// 还剩几拍。
    left: Cell<u64>,
    /// 预算用完了：1 是指令，2 是时间。用完就一直报错到下次 `arm`。
    spent: Cell<u8>,
    deadline: Cell<Option<Instant>>,
}

impl Allowance {
    fn message(&self) -> &'static str {
        if self.spent.get() == 2 {
            TIME_MESSAGE
        } else {
            BUDGET_MESSAGE
        }
    }
}

pub struct Sandbox {
    lua: Lua,
    budget: Rc<Allowance>,
    ticks: u64,
}

impl Sandbox {
    pub fn new(budget: Budget) -> Result<Sandbox, LuaError> {
        // 不给 io、os、package、debug。mlua 的 ALL_SAFE 仍带着 io 与 os.execute，2026-12-15 实测。
        let libs = StdLib::TABLE | StdLib::STRING | StdLib::UTF8 | StdLib::MATH;
        let lua = Lua::new_with(libs, LuaOptions::default())?;
        let memory_mb = budget.memory_mb.clamp(MIN_MEMORY_MB, MAX_MEMORY_MB);
        lua.set_memory_limit(memory_mb as usize * 1024 * 1024)?;
        lua.set_named_registry_value(MEMORY_LIMIT_KEY, (memory_mb * 1024 * 1024) as mlua::Integer)?;
        let ticks = (budget.instructions / u64::from(TICK_INSTRUCTIONS)).max(1);
        let shared = Rc::new(Allowance {
            left: Cell::new(ticks),
            spent: Cell::new(0),
            deadline: Cell::new(None),
        });
        let counter = Rc::clone(&shared);
        // 两种事件都挂：计数钩子管指令与纯 VM 的重活；调用钩子在每次进函数时看一眼表。
        // 排一张大表、复制一条长串各只算几条指令，光靠计数钩子，两次查表之间能塞进几百次这样的调用。
        lua.set_hook(
            HookTriggers::new()
                .every_nth_instruction(TICK_INSTRUCTIONS)
                .on_calls(),
            move |_, debug| {
                // 只有计数事件扣拍。调用、尾调用这类事件只看一眼表。
                if debug.event() != DebugEvent::Count {
                    return check_clock(&counter);
                }
                if counter.left.get() == 0 {
                    counter.spent.set(1);
                    return Err(LuaError::RuntimeError(BUDGET_MESSAGE.into()));
                }
                check_clock(&counter)?;
                counter.left.set(counter.left.get() - 1);
                Ok(VmState::Continue)
            },
        )?;
        seal(&lua, Rc::clone(&shared))?;
        Ok(Sandbox {
            lua,
            budget: shared,
            ticks,
        })
    }

    pub fn lua(&self) -> &Lua {
        &self.lua
    }

    /// 进一段 mod 代码之前把预算拨满。每次回调各算各的，上一次没用完的不结转。
    pub fn arm(&self) {
        self.budget.left.set(self.ticks);
        self.budget.spent.set(0);
        self.budget
            .deadline
            .set(Some(Instant::now() + CALLBACK_TIME_LIMIT));
    }
}

/// xpcall 的消息处理函数换成自己人：它先把 Rust 那边抛出的 userdata 错改成一句话，再交给 mod 给的处理函数。
fn redirect_message_handler(lua: &Lua, args: &mut MultiValue) -> mlua::Result<()> {
    let Some(Value::Function(user)) = args.iter().nth(1).cloned() else {
        // 没给函数，交给原版的 xpcall 去报类型错。
        return Ok(());
    };
    let shim = lua.create_function(move |lua, error: Value| -> mlua::Result<Value> {
        let error = match &error {
            Value::Error(error) => Value::String(lua.create_string(error_text(error))?),
            other => other.clone(),
        };
        user.call(error)
    })?;
    let mut out = MultiValue::new();
    out.extend(args.iter().take(2).cloned());
    out.pop_back();
    out.push_back(Value::Function(shim));
    out.extend(args.iter().skip(2).cloned());
    *args = out;
    Ok(())
}

/// Rust 回调抛出的错在 Lua 里的话。mlua 给它们套一层栈回溯，只留里面那一句。
fn error_text(error: &mlua::Error) -> String {
    match error {
        mlua::Error::CallbackError { cause, .. } => error_text(cause),
        mlua::Error::RuntimeError(message) | mlua::Error::MemoryError(message) => message.clone(),
        other => other.to_string(),
    }
}

fn check_clock(budget: &Allowance) -> mlua::Result<VmState> {
    if budget
        .deadline
        .get()
        .is_some_and(|deadline| Instant::now() >= deadline)
    {
        budget.spent.set(2);
        return Err(LuaError::RuntimeError(TIME_MESSAGE.into()));
    }
    Ok(VmState::Continue)
}

/// 基础库是整个装进来的，里面有几样不该留给 mod：读盘的、能吞掉预算错的、能挂上拦不住的析构函数的。
fn seal(lua: &Lua, budget: Rc<Allowance>) -> Result<(), LuaError> {
    let globals = lua.globals();
    // 2026-12-15 实测：mlua 的基础库带着 load、loadfile、dofile，dofile 读得到盘上任何文件并执行，
    // `key = "..."` 这种内容当 Lua 赋值跑完就成了 mod 的全局量。清单里没声明过的东西一样读不到才对。
    for name in ["load", "loadfile", "dofile"] {
        globals.raw_set(name, Value::Nil)?;
    }
    // hook 抛出的错是普通的 Lua 错误，pcall 接得住。`while true do pcall(f) end` 就在预算用完之后一直转。
    // 包一层：保护调用回来时预算已经用完，就把错接着往上抛。
    for name in ["pcall", "xpcall"] {
        let original: Function = globals.raw_get(name)?;
        let key = format!("{name}_orig");
        lua.set_named_registry_value(&key, original)?;
        let budget = Rc::clone(&budget);
        globals.raw_set(
            name,
            lua.create_function(move |lua, mut args: MultiValue| {
                let original: Function = lua.named_registry_value(&key)?;
                if key == "xpcall_orig" {
                    redirect_message_handler(lua, &mut args)?;
                }
                let mut results = original.call::<MultiValue>(args)?;
                if budget.spent.get() != 0 {
                    return Err(LuaError::RuntimeError(budget.message().into()));
                }
                // 没接住时第二个值是错。Rust 这边的函数抛出的错在 Lua 里是个 userdata，拿去拼字符串会炸，
                // 换成一句话。mod 自己 error 进去的值不动。
                let failed = results.front() == Some(&Value::Boolean(false));
                if failed
                    && let Some(slot) = results.iter_mut().nth(1)
                    && let Value::Error(error) = slot
                {
                    let text = error_text(error).to_owned();
                    *slot = Value::String(lua.create_string(text)?);
                }
                Ok(results)
            })?,
        )?;
    }
    // Lua 跑 __gc 析构函数时会关掉 hook，里面的死循环谁都拦不住，一次 GC 就把进程卡死。
    // Lua 只在设元表那一刻看 __gc 在不在，所以拦这一处就够。
    let original: Function = globals.raw_get("setmetatable")?;
    lua.set_named_registry_value("setmetatable_orig", original)?;
    globals.raw_set(
        "setmetatable",
        lua.create_function(|lua, args: MultiValue| -> mlua::Result<MultiValue> {
            if let Some(Value::Table(metatable)) = args.iter().nth(1)
                && !metatable.raw_get::<Value>("__gc")?.is_nil()
            {
                return Err(LuaError::RuntimeError(
                    "__gc 在 mod 里不能用：析构函数跑的时候拦不住跑飞的代码，要清理用 <close>"
                        .into(),
                ));
            }
            let original: Function = lua.named_registry_value("setmetatable_orig")?;
            original.call(args)
        })?,
    )?;
    // 模式匹配换成带步数上限的实现，见 `pattern`。
    let string: Table = globals.raw_get("string")?;
    string.raw_set(
        "find",
        lua.create_function(|lua, args: MultiValue| fns::find_or_match(lua, &args, true))?,
    )?;
    string.raw_set(
        "match",
        lua.create_function(|lua, args: MultiValue| fns::find_or_match(lua, &args, false))?,
    )?;
    string.raw_set(
        "gmatch",
        lua.create_function(|lua, args: MultiValue| Ok(Value::Function(fns::gmatch(lua, &args)?)))?,
    )?;
    string.raw_set(
        "gsub",
        lua.create_function(|lua, args: MultiValue| fns::gsub(lua, &args))?,
    )?;
    fns::install(lua)?;
    Ok(())
}

/// Lua 值转成 JSON，给宿主看参数。空表当成空对象。
///
/// 自己写而不用 mlua 自带的反序列化：那一套遇到既有数组项又有具名项的表，会悄悄只留下数组项，
/// 作者写错一个键只换来一句“要是一个对象”；非 UTF-8 的串、`0/0` 也各有各的去向。
/// 这里逐条报清楚。递归按当前路径查环，同一张表被引用两次不算环。
pub fn to_json(lua: &Lua, value: Value) -> Result<Json, LuaError> {
    let mut budget = JsonBudget::for_lua(lua);
    budget.take_node()?;
    convert(lua, value, &mut HashSet::new(), 0, &mut budget)
}

fn bad(what: impl AsRef<str>) -> LuaError {
    LuaError::RuntimeError(format!("表转 JSON：{}", what.as_ref()))
}

fn convert(
    lua: &Lua,
    value: Value,
    path: &mut HashSet<*const std::ffi::c_void>,
    depth: usize,
    budget: &mut JsonBudget,
) -> Result<Json, LuaError> {
    if depth > MAX_JSON_DEPTH {
        return Err(bad(format!("嵌套超过 {MAX_JSON_DEPTH} 层")));
    }
    Ok(match value {
        Value::Nil => Json::Null,
        Value::Boolean(flag) => Json::Bool(flag),
        Value::Integer(i) => i.into(),
        Value::Number(f) => match serde_json::Number::from_f64(f) {
            Some(number) => Json::Number(number),
            None => return Err(bad(format!("{f} 不是有限的数字"))),
        },
        Value::String(text) => {
            budget.take_bytes(text.as_bytes().len())?;
            match text.to_str() {
                Ok(text) => Json::String(text.to_owned()),
                Err(_) => return Err(bad("字符串不是 UTF-8")),
            }
        }
        Value::Table(table) => {
            let key = table.to_pointer();
            if !path.insert(key) {
                return Err(bad("表里引用了它自己"));
            }
            let json = table_json(lua, &table, path, depth, budget);
            path.remove(&key);
            json?
        }
        other => {
            return Err(bad(format!(
                "{} 转不了，只能给字符串、数字、布尔与表",
                other.type_name()
            )));
        }
    })
}

fn table_json(
    lua: &Lua,
    table: &Table,
    path: &mut HashSet<*const std::ffi::c_void>,
    depth: usize,
    budget: &mut JsonBudget,
) -> Result<Json, LuaError> {
    // 先把键值对抄出来再递归：遍历期间 Lua 状态被这个迭代器占着，递归里再开一次会重入。
    // 边迭代边扣节点与键字节预算，禁止无界 collect。
    let mut pairs: Vec<(Value, Value)> = Vec::new();
    for entry in table.pairs::<Value, Value>() {
        let (key, value) = entry?;
        budget.take_node()?;
        if let Value::String(ref text) = key {
            budget.take_bytes(text.as_bytes().len())?;
        }
        pairs.push((key, value));
    }
    let mut items: Vec<Option<Json>> = Vec::new();
    let mut object = Map::new();
    let count = pairs.len();
    for (key, value) in pairs {
        let json = convert(lua, value, path, depth + 1, budget)?;
        match key {
            Value::Integer(index) if index >= 1 => {
                if !object.is_empty() {
                    return Err(bad("既有数组项又有具名项，只能二选一"));
                }
                let index = index as usize - 1;
                // 连着排的数组，下标不会超过元素个数。超了就是 { [1000000] = 1 } 这种。
                if index >= count {
                    return Err(bad("数组的下标要从 1 连着排"));
                }
                if index >= items.len() {
                    items.resize(index + 1, None);
                }
                items[index] = Some(json);
            }
            Value::Integer(_) => return Err(bad("表的键只能是字符串或从 1 起的整数")),
            Value::String(text) => {
                if !items.is_empty() {
                    return Err(bad("既有数组项又有具名项，只能二选一"));
                }
                let text = text
                    .to_str()
                    .map_err(|_| bad("表的键不是 UTF-8"))?
                    .to_owned();
                object.insert(text, json);
            }
            other => {
                return Err(bad(format!(
                    "表的键只能是字符串或从 1 起的整数，{} 不行",
                    other.type_name()
                )));
            }
        }
    }
    if items.is_empty() {
        return Ok(Json::Object(object));
    }
    let filled: Option<Vec<Json>> = items.into_iter().collect();
    match filled {
        Some(array) => Ok(Json::Array(array)),
        None => Err(bad("数组的下标要从 1 连着排")),
    }
}

/// JSON 转 Lua 值，给 mod 递参数与现状。不用 mlua 自带的 serde 转换：它把 `null` 变成一个空指针 userdata，
/// 不是 `nil`。主人没在用软件时 `state.focus == nil` 会是 false，mod 一写 `if s.focus then s.focus.app` 就炸。
/// 这里 `null` 一律是 `nil`，对象里的空字段干脆不设。深度不用防：模型给的参数经 serde_json 解析，最深 128 层，
/// 2026-12-15 实测超过就报 recursion limit exceeded。
pub fn from_json(lua: &Lua, json: &Json) -> Result<Value, LuaError> {
    Ok(match json {
        Json::Null => Value::Nil,
        Json::Bool(b) => Value::Boolean(*b),
        Json::Number(n) => match n.as_i64() {
            Some(i) => Value::Integer(i),
            None => Value::Number(n.as_f64().unwrap_or(0.0)),
        },
        Json::String(text) => Value::String(lua.create_string(text)?),
        Json::Array(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (index, item) in items.iter().enumerate() {
                if !item.is_null() {
                    table.raw_set(index + 1, from_json(lua, item)?)?;
                }
            }
            Value::Table(table)
        }
        Json::Object(map) => {
            let table = lua.create_table_with_capacity(0, map.len())?;
            for (key, item) in map {
                if !item.is_null() {
                    table.raw_set(key.as_str(), from_json(lua, item)?)?;
                }
            }
            Value::Table(table)
        }
    })
}

#[cfg(test)]
mod cases;
