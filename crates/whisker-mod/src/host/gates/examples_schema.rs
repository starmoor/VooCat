//! 官方示例 mod 全量加载检查与 `docs/mod.schema.json` 清单约束对齐回归测试。
//!
//! 子模块导航：schema 枚举与边界测试 `bounds`、官方示例 mod 全量加载校验 `examples`。

mod bounds;
mod examples;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

use crate::manifest::Permission;

const EXPECTED_EXAMPLES: &[&str] = &[
    "cozy-lines-v2",
    "night-owl",
    "pixel-cat-v2",
    "polite-cat",
    "shadow-cat",
    "summer-soda",
    "winter-snow",
];

fn repo_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn load_schema() -> Value {
    let path = repo_path("docs/mod.schema.json");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("读取 {} 失败：{e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("解析 {} 失败：{e}", path.display()))
}

fn schema_str_enum(schema: &Value, pointer: &str) -> BTreeSet<String> {
    schema
        .pointer(pointer)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("schema 缺少数组 {pointer}"))
        .iter()
        .map(|v| {
            v.as_str()
                .unwrap_or_else(|| panic!("schema {pointer} 存在非字符串项：{v}"))
                .to_string()
        })
        .collect()
}

fn schema_i64(schema: &Value, pointer: &str) -> i64 {
    schema
        .pointer(pointer)
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("schema 缺少整数 {pointer}"))
}

fn schema_u64(schema: &Value, pointer: &str) -> u64 {
    schema
        .pointer(pointer)
        .and_then(Value::as_u64)
        .unwrap_or_else(|| panic!("schema 缺少非负整数 {pointer}"))
}

fn all_permissions() -> &'static [Permission] {
    // 显式列出全部枚举变体并用穷尽 match 防漏检：若未来新增权限变体，编译即报错提醒同步 schema。
    const ALL: &[Permission] = &[
        Permission::Speak,
        Permission::Act,
        Permission::Reminders,
        Permission::Memory,
        Permission::State,
        Permission::Assets,
        Permission::Appearance,
    ];
    for perm in ALL {
        match perm {
            Permission::Speak
            | Permission::Act
            | Permission::Reminders
            | Permission::Memory
            | Permission::State
            | Permission::Assets
            | Permission::Appearance => {}
        }
    }
    ALL
}
