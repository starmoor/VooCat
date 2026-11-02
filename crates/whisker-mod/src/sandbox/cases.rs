//! 沙箱的测试：读盘的函数不在、`__gc` 挂不上、`pcall` 循环绕不过预算、墙钟拦得住 C 函数循环、表转 JSON 的边界。
//! 每条都对应 2026-12-15 实测过的一个洞。

use std::time::{Duration, Instant};

use serde_json::json;

use super::{BUDGET_MESSAGE, TIME_MESSAGE, from_json, to_json};
use crate::testkit::{eval, fixture, sandbox as new_sandbox};
use crate::{Intent, manifest::Budget};

#[test]
fn nothing_that_touches_the_disk_is_left_in_the_globals() {
    // mlua 的基础库带着 load、loadfile、dofile，dofile 读得到盘上任何文件并执行。
    let sandbox = new_sandbox(Budget::default().instructions, Budget::default().memory_mb);
    let out = eval(
        &sandbox,
        r#"
        local names = {}
        for _, name in ipairs({ "io", "os", "package", "debug", "coroutine", "require", "dofile",
                                "loadfile", "load", "rawset", "getmetatable", "pcall", "string", "table", "math", "utf8" }) do
            names[#names + 1] = name .. "=" .. type(_G[name])
        end
        return table.concat(names, " ")
        "#,
    );
    for gone in [
        "io=nil",
        "os=nil",
        "package=nil",
        "debug=nil",
        "coroutine=nil",
        "require=nil",
        "dofile=nil",
        "loadfile=nil",
        "load=nil",
    ] {
        assert!(out.contains(gone), "{gone}: {out}");
    }
    for kept in [
        "pcall=function",
        "string=table",
        "table=table",
        "math=table",
        "utf8=table",
    ] {
        assert!(out.contains(kept), "{kept}: {out}");
    }
}

#[test]
fn a_file_on_disk_cannot_be_read_by_any_remaining_route() {
    let dir = std::env::temp_dir().join(format!("voocat-mod-seal-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("secret.lua"), "leaked = 'top_secret'\n").unwrap();
    let path = dir.join("secret.lua");
    let sandbox = new_sandbox(Budget::default().instructions, Budget::default().memory_mb);
    let out = eval(
        &sandbox,
        &format!(
            r#"
            local ok, err = pcall(function() return dofile("{path}") end)
            local ok2, err2 = pcall(function() return loadfile("{path}") end)
            return tostring(ok) .. "|" .. tostring(leaked) .. "|" .. tostring(ok2)
            "#,
            path = path.display().to_string().replace('\\', "/")
        ),
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(out, "false|nil|false", "盘上的文件读不到也执行不了");
}

#[test]
fn a_gc_finalizer_cannot_be_registered() {
    // Lua 跑 __gc 时会关掉 hook，析构函数里的死循环谁都拦不住，一次 GC 就把进程卡死。
    let sandbox = new_sandbox(Budget::default().instructions, Budget::default().memory_mb);
    let out = eval(
        &sandbox,
        r#"
        local refused = 0
        for _, mt in ipairs({ { __gc = function() end }, { __gc = false } }) do
            if not pcall(setmetatable, {}, mt) then refused = refused + 1 end
        end
        -- 设完元表再补 __gc：Lua 只在设的那一刻看，之后加的不算析构函数，所以这里放行也挂不上。
        -- __gc 藏在元表的 __index 后面同理。
        local ran = 0
        for i = 1, 2000 do
            local mt = {}
            setmetatable({}, mt)
            mt.__gc = function() ran = ran + 1 end
        end
        local hidden = setmetatable({}, { __index = { __gc = function() ran = ran + 100 end } })
        for i = 1, 2000 do setmetatable({}, hidden) end
        -- 字符串共享的那张元表是可写的，往上挂 __gc 也不算数：Lua 不给字符串登记析构函数。
        local on_strings = 0
        getmetatable("").__gc = function() on_strings = on_strings + 1 end
        for i = 1, 2000 do local text = "scratch " .. i end
        collectgarbage("collect")
        -- 正常的元表照用。
        local point = setmetatable({}, { __index = function(_, key) return key .. "!" end, __close = function() end })
        return refused .. " " .. ran .. " " .. on_strings .. " " .. point.hi
        "#,
    );
    assert_eq!(out, "2 0 0 hi!", "{out}");
    let out = eval(
        &sandbox,
        r#"
        local ok, err = pcall(setmetatable, {}, { __gc = function() end })
        return type(err) .. " " .. tostring(err)
        "#,
    );
    assert!(out.contains("string") && out.contains("__gc"), "{out}");
}

#[test]
fn a_loop_of_pcall_cannot_outlive_the_instruction_budget() {
    // hook 抛的错 pcall 接得住。修之前这段永远不返回。
    let sandbox = new_sandbox(Budget::default().instructions, Budget::default().memory_mb);
    for code in [
        r#"
        local caught = 0
        local ok = pcall(function()
            while true do
                if not pcall(function() while true do end end) then caught = caught + 1 end
            end
        end)
        return tostring(ok) .. " " .. caught
        "#,
        r#"
        local caught = 0
        local ok = xpcall(function()
            while true do
                if not xpcall(function() while true do end end, function(message) return message end) then caught = caught + 1 end
            end
        end, function(message) return message end)
        return tostring(ok) .. " " .. caught
        "#,
        r#"
        local ok = pcall(function()
            while true do pcall(function() return string.find(string.rep("a", 8000), "(a+)(a+)b") end) end
        end)
        return tostring(ok)
        "#,
    ] {
        let started = Instant::now();
        let out = eval(&sandbox, code);
        assert!(
            out.contains(BUDGET_MESSAGE) || out.contains(TIME_MESSAGE),
            "{out}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "花了 {:?}",
            started.elapsed()
        );
    }
}

#[test]
fn a_loop_of_heavy_c_calls_is_cut_off_by_the_clock() {
    // 排一张大表、复制一条长串各只算几条指令，修之前在 500 万条指令的预算里能占住主循环一分钟以上。
    let sandbox = new_sandbox(5_000_000, 8);
    for work in [
        r#"local s = string.rep("a", 1000000); for i = 1, 100000000 do string.upper(s) end"#,
        r#"local t = {}; for i = 1, 200000 do t[i] = (i * 7919) % 1000003 end; for i = 1, 100000000 do table.sort(t) end"#,
    ] {
        let started = Instant::now();
        let out = eval(&sandbox, work);
        assert!(out.contains(TIME_MESSAGE), "{out}");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "花了 {:?}",
            started.elapsed()
        );
    }
    // 纯指令的循环仍然由指令预算管，报的是指令那句话。
    let sandbox = new_sandbox(500_000, 8);
    let out = eval(&sandbox, r#"while true do end; return "x""#);
    assert!(out.contains(BUDGET_MESSAGE), "{out}");
}

#[test]
fn an_error_caught_by_pcall_is_a_plain_string() {
    // Rust 这边的函数抛出的错在 Lua 里本来是个 userdata，mod 拿去拼字符串会炸。
    let sandbox = new_sandbox(Budget::default().instructions, Budget::default().memory_mb);
    let out = eval(
        &sandbox,
        r#"
        local ok, err = pcall(string.find, "abc", "%")
        local ok2, err2 = xpcall(string.gsub, function(message) return "处理过：" .. type(message) end, "abc", "(a", "%1")
        local ok3, err3 = pcall(string.find, {}, "x")
        -- mod 自己 error 进去的值原样交回。
        local ok4, err4 = pcall(function() error({ code = 7 }) end)
        return type(err) .. " " .. err .. "|" .. tostring(err2) .. "|" .. type(err3) .. " " .. err3 .. "|" .. type(err4) .. err4.code
        "#,
    );
    assert_eq!(
        out,
        "string malformed pattern (ends with '%')|处理过：string|string bad argument #1 to 'find' (string expected, got table)|table7",
        // 替换串要的捕获没闭合，C 实现也报 unfinished capture。
        "{out}"
    );
}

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
