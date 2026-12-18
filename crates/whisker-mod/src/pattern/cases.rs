//! 模式匹配的测试：与 Lua 自带的 C 实现逐例对照返回值与报错。
//! 子模块导航：步数/内存上限与字面查找单测 limits。

mod limits;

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
