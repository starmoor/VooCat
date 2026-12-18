//! 沙箱的 JSON 与 Lua 值互转边界、null 映射、DAG 限制及钩子开销测试。

use std::time::{Duration, Instant};

use serde_json::json;

use super::super::{from_json, to_json};
use crate::testkit::{fixture, sandbox as new_sandbox};
use crate::{Intent, manifest::Budget};

#[test]
fn json_from_lua_reports_mixed_keys_cycles_and_depth() {
    let sandbox = new_sandbox(Budget::default().instructions, Budget::default().memory_mb);
    let lua = sandbox.lua();
    let json = |code: &str| -> Result<serde_json::Value, String> {
        sandbox.arm();
        let value: mlua::Value = lua.load(code).eval().unwrap();
        to_json(lua, value).map_err(|e| e.to_string())
    };
    assert_eq!(json("return {}").unwrap(), json!({}));
    assert_eq!(json("return { 1, 2, 3 }").unwrap(), json!([1, 2, 3]));
    assert_eq!(
        json(r#"return { type = "object", properties = { topic = { type = "string" } }, required = { "text" } }"#).unwrap(),
        json!({"type": "object", "properties": {"topic": {"type": "string"}}, "required": ["text"]})
    );
    assert_eq!(
        json("return { a = 1.5, b = math.maxinteger }").unwrap(),
        json!({"a": 1.5, "b": i64::MAX})
    );
    // 同一张表被引用两次不算环。
    assert_eq!(
        json("local child = { v = 1 }; return { p = child, q = child }").unwrap(),
        json!({"p": {"v": 1}, "q": {"v": 1}})
    );
    // 元表不跟着跑。
    assert_eq!(
        json("return setmetatable({}, { __index = function() error('跑了 __index') end })")
            .unwrap(),
        json!({})
    );
    for (code, needle) in [
        (
            "return { type = 'object', [1] = 'x' }",
            "既有数组项又有具名项",
        ),
        ("return { [2] = 'a' }", "从 1 连着排"),
        ("return { [1000000] = 1 }", "从 1 连着排"),
        ("return { 1, nil, 3 }", "从 1 连着排"),
        ("return { [0] = 'a' }", "从 1 起的整数"),
        ("local t = {}; t.self = t; return t", "引用了它自己"),
        (
            "local t = {}; t.a = {}; t.a.b = t; return t",
            "引用了它自己",
        ),
        ("return { a = 0/0 }", "不是有限的数字"),
        ("return { a = 1/0 }", "不是有限的数字"),
        ("return { a = function() end }", "转不了"),
        (
            "return { [setmetatable({}, { __tostring = function() error('x') end })] = 1 }",
            "表的键",
        ),
        ("return { a = \"\\xff\" }", "不是 UTF-8"),
        (
            "local t = {}; for i = 1, 70 do t = { a = t } end; return t",
            "嵌套超过 64 层",
        ),
    ] {
        let err = json(code).err().unwrap_or_else(|| format!("{code} 没报错"));
        assert!(err.contains(needle), "{code}: {err}");
    }
    // 64 层以内放行。
    assert!(json("local t = {}; for i = 1, 64 do t = { a = t } end; return t").is_ok());
}

#[test]
fn json_into_lua_keeps_null_as_nil() {
    let sandbox = new_sandbox(Budget::default().instructions, Budget::default().memory_mb);
    let lua = sandbox.lua();
    sandbox.arm();
    let value = from_json(
        lua,
        &json!({"focus": null, "n": -3, "f": 1.5, "big": 18446744073709551615u64, "list": [1, null, 3], "empty": {}}),
    )
    .unwrap();
    lua.globals().set("got", value).unwrap();
    let out: String = lua
        .load(
            r#"
        local parts = {
            "focus=" .. tostring(got.focus), "n=" .. got.n, "f=" .. got.f,
            "big=" .. math.type(got.big), "list=" .. #got.list .. "/" .. tostring(got.list[2]),
            "empty=" .. tostring(next(got.empty) == nil),
        }
        return table.concat(parts, " ")
        "#,
        )
        .eval()
        .unwrap();
    assert_eq!(out, "focus=nil n=-3 f=1.5 big=float list=3/nil empty=true");
}

#[test]
fn a_hook_costs_a_fixed_share_of_lua_time_not_a_fee_per_tick() {
    // 2026-12-15 实测，Apple Silicon，release：同一段一百二十万条指令的循环原味 4.4 毫秒，挂了钩子 7.3 毫秒。
    // 这六成与每几千条指令查一次无关，一千条与一万条一个价，是 Lua 只要挂了 hook 就每条指令多走一趟
    // luaG_traceexec 的固定代价；查一次本身只多约 90 纳秒。所以查得勤一点几乎白送，超时能拦得更准。
    let code = r#"
    local sum = 0
    for i = 1, 400000 do sum = sum + i % 7 end
    return sum
    "#;
    let time = |lua: &mlua::Lua| -> Duration {
        let started = Instant::now();
        let _: i64 = lua.load(code).eval().unwrap();
        started.elapsed()
    };
    let plain = time(&crate::testkit::oracle());
    let ours = time(new_sandbox(5_000_000, 8).lua());
    eprintln!("没有钩子 {plain:?}，挂了计数与调用钩子 {ours:?}");
    assert!(ours < plain * 4, "钩子太贵：{plain:?} 对 {ours:?}");
}

#[test]
fn null_in_json_is_nil_in_lua_not_a_userdata() {
    let fx = fixture();
    fx.add(
        "prober",
        "permissions = [\"state\", \"speak\"]\n",
        r#"
        voocat.tool {
            name = "probe",
            description = "看一眼",
            run = function(args)
                local s = voocat.state()
                local parts = {}
                for _, key in ipairs({ "focus", "note", "missing", "zero", "neg", "frac", "flag", "name" }) do
                    local v = args[key]
                    parts[#parts + 1] = key .. "=" .. (v == nil and "nil" or tostring(v))
                end
                parts[#parts + 1] = "state=" .. tostring(s.nowhere == nil)
                parts[#parts + 1] = "empty=" .. tostring(args.empty ~= nil and next(args.empty) == nil)
                voocat.say(table.concat(parts, " "))
            end,
        }
        "#,
    );
    let mut host = fx.host();
    // 模型给的参数里有 null。mlua 自带的 serde 转换会把它变成空指针 userdata，`== nil` 是 false。
    let intents = host
        .call_tool(
            "prober__probe",
            json!({
                "focus": null, "note": null, "zero": 0, "neg": -3, "frac": 1.5,
                "flag": false, "name": "喵", "empty": {}
            }),
        )
        .unwrap();
    assert_eq!(
        intents,
        vec![Intent::Say {
            text: "focus=nil note=nil missing=nil zero=0 neg=-3 frac=1.5 flag=false name=喵 state=true empty=true"
                .into()
        }]
    );
    // 不给参数也一样，整份是 nil 时连 args 本身都不该是 userdata。
    assert!(host.call_tool("prober__probe", json!(null)).is_ok());
}

#[test]
fn to_json_rejects_60_layer_shared_dag_and_huge_table_quickly() {
    let sb = new_sandbox(Budget::default().instructions, Budget::default().memory_mb);
    sb.arm();
    let dag: mlua::Value = sb
        .lua()
        .load("local t = {1}; for _ = 1, 60 do t = {t, t} end; return t")
        .eval()
        .unwrap();
    let err = to_json(sb.lua(), dag).unwrap_err().to_string();
    assert!(err.contains("元素总数超过"), "{err}");

    let wide: mlua::Value = sb
        .lua()
        .load("local t = {}; for i = 1, 5000 do t[i] = i end; return t")
        .eval()
        .unwrap();
    let err = to_json(sb.lua(), wide).unwrap_err().to_string();
    assert!(err.contains("元素总数超过"), "{err}");

    let huge_str: mlua::Value = sb
        .lua()
        .load("local s = string.rep('a', 300000); return { k = s }")
        .eval()
        .unwrap();
    let err = to_json(sb.lua(), huge_str).unwrap_err().to_string();
    assert!(err.contains("字节数超出预算"), "{err}");
}
