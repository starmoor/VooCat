//! 仓库工具 `xtask` 单元测试：首行校验、模块树排序、资源摘要提取、转义、CRLF 拼接、符号链接跳过与参数解析。

use super::*;

fn sample_entry(krate: &str, rel_src: &str, lines: usize) -> Entry {
    Entry {
        krate: krate.to_string(),
        rel_src: rel_src.to_string(),
        full_path: format!("crates/{krate}/src/{rel_src}"),
        doc: "说明".to_string(),
        lines,
    }
}

#[test]
fn validates_first_line_completeness_and_bom() {
    assert!(validate_doc_line("").is_some());
    assert!(validate_doc_line("2D 骨骼系统：").is_some());
    assert!(validate_doc_line("展示饥饿、口渴、").is_some());
    assert!(validate_doc_line("坐标是 192×192，").is_some());
    assert!(validate_doc_line("2D 骨骼系统与弹簧混合器。").is_none());
    assert!(validate_doc_line("`voocat` 表（纯数据）").is_none());
    assert_eq!(strip_bom("\u{feff}//! 标题", 0), "//! 标题");
    assert_eq!(strip_bom("\u{feff}//! 标题", 1), "\u{feff}//! 标题");
}

#[test]
fn escapes_markdown_cells_without_double_escaping() {
    assert_eq!(escape_cell("a|b|c"), r"a\|b\|c");
    assert_eq!(escape_cell(r"a\|b"), r"a\|b");
    assert_eq!(escape_cell(r"a\\|b"), r"a\\\|b");
    assert_eq!(escape_cell("line1\r\nline2\rline3"), "line1  line2 line3");
    assert_eq!(code_span("id`a|b\n"), r"`ida\|b`");
}

#[test]
fn module_sort_handles_roots_nested_lib_and_backslashes() {
    let mut items = vec![
        "world/tests/action.rs",
        "pack\\tests.rs",
        "alpha.rs",
        "main.rs",
        "lib.rs",
        "world/tests.rs",
        "pack-dash.rs",
        "pack.rs",
        "world.rs",
        "pack_extra.rs",
        "commands/mod.rs",
        "commands/lib.rs",
        "commands/bench.rs",
    ];
    items.sort_by_key(|p| module_sort_key(p));
    assert_eq!(
        items,
        vec![
            "lib.rs",
            "main.rs",
            "alpha.rs",
            "commands/mod.rs",
            "commands/bench.rs",
            "commands/lib.rs",
            "pack.rs",
            "pack\\tests.rs",
            "pack-dash.rs",
            "pack_extra.rs",
            "world.rs",
            "world/tests.rs",
            "world/tests/action.rs",
        ]
    );
}

#[test]
fn summarizes_lua_toml_and_json_edge_cases() {
    // Lua：跳过空注释、BOM、块注释；不在代码正文处误抓 TODO。
    let lua = "\u{feff}--\n--[[ block\ncomment ]]\n--- 影子猫：一个配色包。\nvoocat.look({})";
    assert_eq!(
        summarize_asset(Path::new("init.lua"), lua),
        "影子猫：一个配色包。"
    );
    assert_eq!(
        summarize_asset(Path::new("init.lua"), "local x = 1\n-- TODO later\n"),
        "Lua 脚本"
    );

    // TOML：忽略子表字段、空值回退、处理行尾 # 注释与单引号/转义、忽略三引号。
    let toml_sub =
        "id = 'shadow-cat'\nname = \"影子\\\"猫\\\"\" # \"note\"\n[tools]\ndescription = \"sub\"\n";
    assert_eq!(
        summarize_asset(Path::new("mod.toml"), toml_sub),
        "mod 清单：影子\"猫\"（`shadow-cat`）"
    );
    let toml_empty = "description = \"   \"\nid = \"x\"\n";
    assert_eq!(
        summarize_asset(Path::new("mod.toml"), toml_empty),
        "mod 清单：`x`"
    );
    let toml_triple = "description = \"\"\"\nmulti\n\"\"\"\nname = \"单行\"\n";
    assert_eq!(
        summarize_asset(Path::new("mod.toml"), toml_triple),
        "TOML 配置：单行"
    );
    let toml_pipe = "description = \"a|b\"\n";
    assert_eq!(summarize_asset(Path::new("mod.toml"), toml_pipe), r"a\|b");

    // JSON：仅提取顶层 description，忽略嵌套对象。
    let json =
        "{\n  \"nested\": {\n    \"description\": \"no\"\n  },\n  \"description\": \"ok\"\n}\n";
    assert_eq!(summarize_asset(Path::new("cfg.json"), json), "ok");
    assert_eq!(summarize_asset(Path::new("cfg.json"), "{}"), "JSON 配置");
}

#[test]
fn splice_index_normalizes_crlf_and_parses_cli_args() {
    let existing = "头\r\n<!-- index:start -->\r\nold\r\n<!-- index:end -->\r\n尾\r\n";
    let (norm, rendered) = splice_index(existing, "new\n").unwrap();
    assert!(!norm.contains('\r'));
    assert!(!rendered.contains('\r'));
    assert_eq!(
        rendered,
        "头\n<!-- index:start -->\nnew\n<!-- index:end -->\n尾\n"
    );
    assert!(splice_index("no marker", "").is_err());

    assert_eq!(parse_index_args(&[]), Some(false));
    assert_eq!(parse_index_args(&["--check".into()]), Some(true));
    assert_eq!(parse_index_args(&["--chekc".into()]), None);
    assert_eq!(parse_index_args(&["--check".into(), "extra".into()]), None);
}

#[test]
fn render_index_aggregates_totals_and_dual_entries() {
    let entries = vec![
        sample_entry("a", "lib.rs", 10),
        sample_entry("a", "main.rs", 20),
        sample_entry("b", "only.rs", 5),
    ];
    let md = render_index(&entries, &[]);
    assert!(md.contains("| `a` | `crates/a/src/` | 2 | 30 | `lib.rs` / `main.rs` |"));
    assert!(md.contains("| `b` | `crates/b/src/` | 1 | 5 | - |"));
    assert!(md.contains("| **合计** | - | **3** | **35** | - |"));
    assert!(!md.contains("内置资源与样例"));
}

#[test]
fn collect_by_ext_skips_hidden_and_symlinks_and_reports_missing_required() {
    let base = env::temp_dir().join(format!("voocat-xtask-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("a.lua"), "-- ok").unwrap();
    fs::write(base.join(".hidden.lua"), "-- skip").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&base, base.join("loop")).unwrap();

    let mut out = Vec::new();
    let mut problems = Vec::new();
    collect_by_ext(&base, &base, &["lua"], true, &mut out, &mut problems);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(out.len(), 1);
    assert!(out[0].ends_with("a.lua"));

    collect_by_ext(
        &base.join("missing-opt"),
        &base,
        &["lua"],
        false,
        &mut out,
        &mut problems,
    );
    assert!(problems.is_empty());

    collect_by_ext(
        &base.join("missing-req"),
        &base,
        &["lua"],
        true,
        &mut out,
        &mut problems,
    );
    assert_eq!(problems.len(), 1);
    let _ = fs::remove_dir_all(&base);
}
