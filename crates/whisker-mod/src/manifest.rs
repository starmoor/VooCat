//! `mod.toml`：一个 mod 的身份、权限与预算。字段写错、id 不合规都在这里拦下。

use std::io;

use serde::Deserialize;

use crate::error::ModError;

/// mod 能做的事。没声明的权限，对应的宿主函数一调就报错。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    /// 让猫说话。
    Speak,
    /// 让猫做动作：伸懒腰、扑、喝、吃。
    Act,
    /// 加定时提醒。
    Reminders,
    /// 读写对主人的长期记忆。
    Memory,
    /// 读猫的现状：在场、数值、前台软件、本地时间。
    State,
    /// 读自己目录里的文件。
    Assets,
    /// 改猫的配色。
    Appearance,
}

/// 一个 mod 一次回调里最多花多少资源。超了这次回调作废，mod 留着。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Budget {
    /// 指令数，按一万条一数。
    pub instructions: u64,
    /// Lua 堆的上限，兆字节。
    pub memory_mb: u64,
}

impl Default for Budget {
    fn default() -> Self {
        Budget {
            instructions: 500_000,
            memory_mb: 8,
        }
    }
}

impl Budget {
    /// 夹进合理范围：写得再小也要能跑完一句赋值，再大也不能拖住主循环。
    pub fn clamped(&self) -> Budget {
        Budget {
            instructions: self.instructions.clamp(10_000, 5_000_000),
            memory_mb: self.memory_mb.clamp(1, 32),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// 入口脚本，只认本目录下的文件名。
    #[serde(default = "default_entry")]
    pub entry: String,
    #[serde(default)]
    pub budget: Budget,
}

fn default_entry() -> String {
    "init.lua".into()
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Manifest, ModError> {
        let manifest: Manifest = toml::from_str(text)
            .map_err(|e| ModError::config(format!("mod.toml 读不出来：{e}")))?;
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<(), ModError> {
        if !is_safe_id(&self.id) {
            return Err(ModError::config(format!(
                "id 只能是小写字母、数字与连字符，2 到 32 个字符，开头是字母：{}",
                self.id
            )));
        }
        if self.name.trim().is_empty() || self.name.chars().count() > 40 {
            return Err(ModError::config("name 要有内容，最多 40 个字"));
        }
        if !is_version(&self.version) {
            return Err(ModError::config(format!(
                "version 要形如 1.0.0：{}",
                self.version
            )));
        }
        if !is_entry(&self.entry) {
            return Err(ModError::config(format!(
                "entry 只能是本目录下的 .lua 文件名，不能带路径：{}",
                self.entry
            )));
        }
        let mut permissions = self.permissions.clone();
        permissions.sort();
        permissions.dedup();
        if permissions.len() != self.permissions.len() {
            return Err(ModError::config("permissions 里有重复项"));
        }
        Ok(())
    }

    pub fn allows(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}

/// 与实例 id 同一条规矩，另外 mod 的工具会以 `<id>__<工具名>` 出现在大模型面前，id 里不能有下划线才拆得回去。
pub fn is_safe_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (2..=32).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

fn is_version(text: &str) -> bool {
    let core = text.split(['-', '+']).next().unwrap_or_default();
    let mut parts = core.split('.');
    let core_ok = (1..=3).all(|_| {
        matches!(parts.next(), Some(p) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    });
    core_ok && parts.next().is_none()
}

fn is_entry(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text.ends_with(".lua")
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
        && !text.starts_with('.')
}

/// 从目录读清单。没有 `mod.toml` 报清楚是哪个目录。
pub fn load(dir: &std::path::Path) -> Result<Manifest, ModError> {
    let path = dir.join("mod.toml");
    let text = std::fs::read_to_string(&path).map_err(|e| {
        let missing = e.kind() == io::ErrorKind::NotFound;
        ModError::config(format!(
            "{}{}",
            path.display(),
            if missing {
                " 不存在，不是 mod 目录"
            } else {
                ""
            }
        ))
    })?;
    Manifest::parse(&text)
}

#[cfg(test)]
mod cases {
    use super::*;

    const FULL: &str = r#"
id = "night-owl"
name = "夜猫子"
version = "0.1.0"
description = "深夜提醒主人去睡"
permissions = ["speak", "reminders"]
"#;

    #[test]
    fn full_manifest_parses_with_defaults() {
        let m = Manifest::parse(FULL).unwrap();
        assert_eq!(m.id, "night-owl");
        assert_eq!(m.entry, "init.lua");
        assert_eq!(m.budget, Budget::default());
        assert!(m.allows(Permission::Speak));
        assert!(!m.allows(Permission::Act));
    }

    #[test]
    fn bad_fields_are_errors_not_guesses() {
        let bad = |text: &str, needle: &str| {
            let err = Manifest::parse(text).err().unwrap().to_string();
            assert!(err.contains(needle), "{needle}: {err}");
        };
        bad(&FULL.replace("night-owl", "Night Owl"), "id 只能是");
        bad(&FULL.replace("0.1.0", "1.2"), "version");
        bad(
            &FULL.replace("[\"speak\", \"reminders\"]", "[\"speak\", \"speak\"]"),
            "重复",
        );
        bad(
            &FULL.replace(
                "permissions = [\"speak\", \"reminders\"]",
                "permission = []",
            ),
            "读不出来",
        );
        bad(
            &FULL.replace(
                "permissions = [\"speak\", \"reminders\"]",
                "entry = \"../x.lua\"",
            ),
            "entry",
        );
        bad(&FULL.replace("name = \"夜猫子\"", "name = \" \""), "name");
    }

    #[test]
    fn budget_is_clamped() {
        let tiny: Budget = toml::from_str("instructions = 1\nmemory_mb = 0").unwrap();
        assert_eq!(
            tiny.clamped(),
            Budget {
                instructions: 10_000,
                memory_mb: 1
            }
        );
        let huge: Budget = toml::from_str("instructions = 999999999\nmemory_mb = 9999").unwrap();
        assert_eq!(
            huge.clamped(),
            Budget {
                instructions: 5_000_000,
                memory_mb: 32
            }
        );
    }

    #[test]
    fn load_reports_a_missing_manifest() {
        let dir = std::env::temp_dir().join(format!("voocat-mod-manifest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let err = load(&dir).unwrap_err().to_string();
        assert!(
            err.contains("mod.toml") && err.contains("不是 mod 目录"),
            "{err}"
        );
        std::fs::write(dir.join("mod.toml"), FULL).unwrap();
        assert_eq!(load(&dir).unwrap().id, "night-owl");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
