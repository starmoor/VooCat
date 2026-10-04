//! 模式匹配的测试：与 Lua 自带的 C 实现逐例对照返回值与报错，另验步数上限把病态模式截住。

use std::time::Instant;

use super::{PATTERN_SUBJECT_LIMIT, STEP_MESSAGE, find_plain, has_specials, strip_anchor};
use crate::manifest::Budget;
use crate::testkit::{eval, oracle, quote, sandbox};

/// 定长的伪随机数，测试失败时按同一个种子能复现。
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

fn subject(rng: &mut Rng) -> String {
    // 偶尔给个数字、表或小数：数字转得成串，后两者该报参数错。
    if rng.below(12) == 0 {
        return rng.pick(&["7", "{}", "1.5", "nil"]).to_string();
    }
    let alphabet = [
        "a", "b", "c", "x", "7", " ", "(", ")", "=", "\n", "\t", "_", "ab", "aa", "B",
    ];
    let lengths = [0, 1, 2, 3, 5, 8, 13, 30];
    (0..lengths[rng.below(lengths.len())])
        .map(|_| rng.pick(&alphabet))
        .collect()
}

fn pattern(rng: &mut Rng) -> String {
    let tokens = [
        "a", "b", "c", "x", "7", " ", "(", ")", "=", ".", "%a", "%d", "%s", "%w", "%p", "%l", "%u",
        "%g", "%c", "%x", "%z", "%A", "%D", "%W", "[ab]", "[^ab]", "[a-c]", "[%s,]", "[%]]", "[a-",
        "[", "]", "*", "+", "-", "?", "(", ")", "()", "%1", "%0", "%b()", "%f[ac]", "^", "$", "%%",
        "%.", "%(", "%b", "%f", "%", "[^", "(a", "a)", "%2",
    ];
    let lengths = [0, 1, 2, 3, 4, 5, 7, 9];
    (0..lengths[rng.below(lengths.len())])
        .map(|_| rng.pick(&tokens))
        .collect()
}

/// 把一串 Lua 值压成一行，两边都比类型与值。报错也走 pcall 接成值。
const HELPERS: &str = r##"
function show(...)
    local n = select("#", ...)
    local parts = {}
    for i = 1, n do
        local v = select(i, ...)
        parts[i] = type(v) .. ":" .. tostring(v)
    end
    return n .. "[" .. table.concat(parts, ",") .. "]"
end
function repl(...)
    local n = select("#", ...)
    local first = ...
    if n == 0 then return "F" end
    if first == "a" then return nil end
    if first == "b" then return false end
    if first == "(" then return 7 end
    if first == ")" then return {} end
    return "<" .. tostring(first) .. ">"
end
table_repl = { a = "A", b = false, [""] = "E", ["7"] = 9, ["("] = {} }
function collect(iter)
    local out = {}
    for i = 1, 40 do
        local ok, a, b, c, d = pcall(iter)
        if not ok then
            out[#out + 1] = "ERR " .. tostring(a)
            break
        end
        if a == nil then break end
        out[#out + 1] = show(a, b, c, d)
    end
    return "N=" .. #out .. " " .. table.concat(out, ";")
end
"##;

fn run(lua: &mlua::Lua, code: &str) -> String {
    lua.load(code)
        .eval::<String>()
        .unwrap_or_else(|e| format!("RUST ERR {e}"))
}

fn inits(rng: &mut Rng) -> &'static str {
    rng.pick(&[
        "nil", "-100", "-5", "-2", "-1", "0", "1", "2", "3", "5", "8", "100", "{}", "1.5", "\"2\"",
        "\"abc\"",
    ])
}

/// 把 `to '...'` 里的函数名换成 X。
fn blank_name(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(" to '") {
        let after = at + " to '".len();
        let end = rest[after..]
            .find("'")
            .map_or(rest.len(), |offset| after + offset + 1);
        out.push_str(&rest[..at]);
        out.push_str(" to 'X'");
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

#[test]
fn random_cases_agree_with_the_c_implementation() {
    let seed = 0x5eed_2026_1215;
    let mut rng = Rng(seed);
    let expected = oracle();
    expected.load(HELPERS).exec().unwrap();
    let ours = sandbox(Budget::default().instructions, Budget::default().memory_mb);
    ours.lua().load(HELPERS).exec().unwrap();
    let mut mismatches = Vec::new();
    let rounds = 3_000;
    for round in 0..rounds {
        let subject = quote(subject(&mut rng).as_bytes());
        let pattern = quote(pattern(&mut rng).as_bytes());
        let init = inits(&mut rng);
        let plain = rng.pick(&["nil", "true", "false"]);
        let max = rng.pick(&["nil", "-1", "0", "1", "2", "100"]);
        let repl = rng.pick(&[
            "\"X\"",
            "\"%0\"",
            "\"%1\"",
            "\"[%2-%0]\"",
            "\"%%\"",
            "\"%3\"",
            "\"a%\"",
            "repl",
            "table_repl",
            "7",
            "nil",
            "true",
        ]);
        let cases = [
            (
                "find",
                format!("return show(pcall(string.find, {subject}, {pattern}, {init}, {plain}))"),
            ),
            (
                "match",
                format!("return show(pcall(string.match, {subject}, {pattern}, {init}))"),
            ),
            (
                "gmatch",
                format!(
                    "local ok, iter = pcall(string.gmatch, {subject}, {pattern}, {init}); if not ok then return show(false, iter) end; return collect(iter)"
                ),
            ),
            (
                "gsub",
                format!("return show(pcall(string.gsub, {subject}, {pattern}, {repl}, {max}))"),
            ),
        ];
        for (_, code) in &cases {
            ours.arm();
            // 报错里的函数名随调用方式变：直接调是 find，经 pcall 是 string.find，别名是 '?'。两边都抹掉再比。
            let (want, got) = (
                blank_name(&run(&expected, code)),
                blank_name(&run(ours.lua(), code)),
            );
            if want != got && mismatches.len() < 8 {
                mismatches.push(format!("{code}\n  C: {want}\n  我们: {got}"));
            }
        }
        if round % 500 == 0 {
            eprintln!("round {round}");
        }
    }
    assert!(
        mismatches.is_empty(),
        "种子 {seed:#x}，与 C 实现不一致的用例：\n{}",
        mismatches.join("\n")
    );
}

#[test]
fn a_pathological_pattern_is_cut_off_by_the_step_limit() {
    let sandbox = sandbox(Budget::default().instructions, Budget::default().memory_mb);
    // 2026-12-15 实测，同一台机器：C 实现在 8 KB 上跑 a-b 要 513 毫秒，(a+)(a+)b 超过 5 秒不返回。
    for pattern in [
        "(a+)(a+)b",
        "(a+)(a+)(a+)b",
        "a*a*b",
        "a-b",
        "(a*)(a*)(a*)(a*)b",
    ] {
        let started = Instant::now();
        let out = crate::testkit::eval(
            &sandbox,
            &format!(
                "local ok, r = pcall(string.find, string.rep(\"a\", {}), {}); return tostring(ok) .. \" \" .. tostring(r)",
                PATTERN_SUBJECT_LIMIT,
                quote(pattern.as_bytes())
            ),
        );
        assert!(out.contains(STEP_MESSAGE), "{pattern}: {out}");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "{pattern} 花了 {:?}",
            started.elapsed()
        );
    }
    // gsub、gmatch 也一样受管。
    let out = crate::testkit::eval(
        &sandbox,
        &format!(
            "local ok, r = pcall(string.gsub, string.rep(\"a\", {}), \"(a+)(a+)b\", \"x\"); return tostring(ok) .. \" \" .. tostring(r)",
            PATTERN_SUBJECT_LIMIT
        ),
    );
    assert!(out.contains(STEP_MESSAGE), "{out}");
}

#[test]
fn plain_search_is_linear_and_not_subject_to_the_length_cap() {
    let sandbox = sandbox(Budget::default().instructions, 32);
    // 4 MB 的草里找一根短针：find 走字面那条路，不受 8 KB 上限管。
    let out = crate::testkit::eval(
        &sandbox,
        r#"
        local hay = string.rep("ab", 2 * 1000 * 1000) .. "needle" .. string.rep("cd", 1000)
        local a, b = string.find(hay, "needle", 1, true)
        local c = string.find(hay, "needle")
        return a .. "," .. b .. "," .. c
        "#,
    );
    assert_eq!(out, "4000001,4000006,4000001", "{out}");
    // 模式那条路才受限。
    let out = crate::testkit::eval(
        &sandbox,
        &format!(
            "local ok, r = pcall(string.find, string.rep(\"a\", {}), \"a+\", 1, false); return tostring(ok) .. \" \" .. tostring(r)",
            PATTERN_SUBJECT_LIMIT + 1
        ),
    );
    assert!(
        out.contains("超过") && out.contains("字面查找不受限"),
        "{out}"
    );
    let out = crate::testkit::eval(
        &sandbox,
        &format!(
            "local ok, r = pcall(string.match, string.rep(\"a\", {}) .. \"needle\", \"needle\"); return tostring(ok) .. \" \" .. tostring(r)",
            PATTERN_SUBJECT_LIMIT + 1
        ),
    );
    assert_eq!(out, "true needle", "字面模式的 match 也走线性那条路");
}

#[test]
fn a_plain_search_with_a_huge_needle_stops_at_its_own_cap() {
    // 针 2 MB、草 4 MB，处处首字节相同：逐个候选都比到针尾，C 的 lmemfind 在这上面是平方级的。
    let started = Instant::now();
    let mut needle = vec![b'a'; 2 * 1024 * 1024];
    needle.pop();
    needle.push(b'b');
    let out = find_plain(&vec![b'a'; 4 * 1024 * 1024], 0, &needle);
    assert_eq!(out.unwrap_err().0, STEP_MESSAGE);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "花了 {:?}",
        started.elapsed()
    );
}

#[test]
fn core_helpers_match_lua_rules() {
    assert!(has_specials(b"a.b"));
    assert!(has_specials(b"a-b"));
    assert!(has_specials(b"(a)"));
    assert!(has_specials(b"^a"));
    assert!(has_specials(b"a%b"));
    assert!(!has_specials(b"plain text 123"));
    assert_eq!(strip_anchor(b"^abc"), (&b"abc"[..], true));
    assert_eq!(strip_anchor(b"abc"), (&b"abc"[..], false));
    assert_eq!(strip_anchor(b"^"), (&b""[..], true));
    assert_eq!(find_plain(b"hello world", 0, b"o").unwrap(), Some(4));
    assert_eq!(find_plain(b"hello world", 5, b"o").unwrap(), Some(2));
    assert_eq!(find_plain(b"hello", 2, b"").unwrap(), Some(0));
    assert_eq!(find_plain(b"hello", 0, b"hello!").unwrap(), None);
    assert_eq!(find_plain(b"hello", 6, b"h").unwrap(), None);
}

#[test]
fn iterators_and_outputs_stay_inside_luas_memory_limit() {
    // 2026-12-15 实测：gmatch 的状态若抄在 Rust 里，三百个迭代器各攥着一份一兆的串，进程常驻内存到 310 MB；
    // gsub 的结果若攒在没有上限的 Vec 里，一次调用到 505 MB。Lua 的上限是 8 MB，两样它都看不见。
    // 这里把上限压到 1 MB，几千个迭代器就到线。每段各用一个新沙箱：Lua 在内存上限上报过一次错之后，
    // 同一个状态里接下来的大块分配会接着报内存不够，那是 Lua 自己的行为，见宿主的
    // `an_out_of_memory_callback_does_not_poison_the_next_one`。
    let full = eval(
        &sandbox(5_000_000, 1),
        r#"
        local big = string.rep("a", 200000) .. "needle"
        local keep = {}
        local made = 0
        local ok, err = pcall(function()
            for i = 1, 100000 do keep[i] = string.gmatch(big, "needle"); made = i end
        end)
        return tostring(ok) .. " " .. made .. " " .. tostring(err):sub(1, 40)
        "#,
    );
    assert!(
        full.starts_with("false ") && full.contains("not enough memory"),
        "迭代器建到内存上限就该停：{full}"
    );
    let fresh = sandbox(5_000_000, 1);
    let out = eval(
        &fresh,
        r#"
        local out = {}
        for word in string.gmatch("k=v a=b", "(%w)=(%w)") do out[#out + 1] = word .. "" end
        return table.concat(out, ",")
        "#,
    );
    assert_eq!(out, "k,a", "{out}");
    let out = eval(
        &fresh,
        r#"
        local ok, result = pcall(string.gsub, string.rep("a", 500), "a", string.rep("x", 100000))
        return tostring(ok) .. " " .. tostring(result):sub(1, 30)
        "#,
    );
    assert_eq!(out, "false not enough memory", "{out}");
    let out = eval(
        &fresh,
        r#"local text, count = string.gsub(string.rep("ab", 1000), "b", "xy"); return #text .. " " .. count"#,
    );
    assert_eq!(out, "3000 1000", "{out}");
}

#[test]
fn position_capture_backreference_does_not_wrap() {
    let mut m = super::Matcher::new(b"()%1");
    assert_eq!(m.search(b"abc", 0, false).unwrap(), None);
}
