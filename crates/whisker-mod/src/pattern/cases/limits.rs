//! 模式匹配的步数上限、字面线性查找、内存约束与辅助函数单元测试。

use std::time::Instant;

use super::{
    Budget, PATTERN_SUBJECT_LIMIT, STEP_MESSAGE, eval, find_plain, has_specials, quote, sandbox,
    strip_anchor,
};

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
        let out = eval(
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
    let out = eval(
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
    let out = eval(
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
    let out = eval(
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
    let out = eval(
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
    let mut m = super::super::Matcher::new(b"()%1");
    assert_eq!(m.search(b"abc", 0, false).unwrap(), None);
}
