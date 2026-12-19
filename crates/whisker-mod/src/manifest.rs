//! `mod.toml`：一个 mod 的身份、权限、预算与 v2 编排元数据。字段写错、id 不合规都在这里拦下。
//! 子模块导航：解析与校验单元测试 `cases`，受限小文本与字节读取 `io`。

use serde::Deserialize;

use crate::error::ModError;

mod io;
pub use io::MAX_MANIFEST_BYTES;
pub(crate) use io::{read_bounded_bytes, read_small_text};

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
    /// 指令数，按一千条一数。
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

/// 清单支持的 `capabilities` 声明白名单。
pub const VALID_CAPABILITIES: &[&str] = &[
    "speech", "look", "pools", "sprites", "tools", "timers", "persona", "signal", "assets",
];

/// 清单允许的 `priority` 区间。
pub const MIN_PRIORITY: i32 = -1000;
pub const MAX_PRIORITY: i32 = 1000;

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
    /// 清单协议版本，默认 1，目前支持 1 或 2。
    #[serde(default = "default_api_version")]
    pub api_version: u32,
    /// 加载优先级，值越大越靠前，范围 `-1000..=1000`，默认 0。
    #[serde(default)]
    pub priority: i32,
    /// 拓扑排序提示：声明本 mod 应在指定 id 之后加载。
    #[serde(default)]
    pub load_after: Vec<String>,
    /// 冲突声明：若所列 id 同时启用则按优先级隔离冲突项。
    #[serde(default)]
    pub conflicts: Vec<String>,
    /// 可选能力标签白名单，用于向宿主声明 mod 具备的能力面。
    #[serde(default)]
    pub capabilities: Vec<String>,
}

fn default_entry() -> String {
    "init.lua".into()
}

fn default_api_version() -> u32 {
    1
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
        if !matches!(self.api_version, 1 | 2) {
            return Err(ModError::config(format!(
                "api_version 只支持 1 或 2：{}",
                self.api_version
            )));
        }
        if !(MIN_PRIORITY..=MAX_PRIORITY).contains(&self.priority) {
            return Err(ModError::config(format!(
                "priority 超出允许范围（{MIN_PRIORITY}..={MAX_PRIORITY}）：{}",
                self.priority
            )));
        }
        let mut permissions = self.permissions.clone();
        permissions.sort();
        permissions.dedup();
        if permissions.len() != self.permissions.len() {
            return Err(ModError::config("permissions 里有重复项"));
        }
        validate_id_list(&self.load_after, &self.id, "load_after", "依赖自身")?;
        validate_id_list(&self.conflicts, &self.id, "conflicts", "与自身冲突")?;
        validate_capabilities(&self.capabilities)?;
        Ok(())
    }

    pub fn allows(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}

fn validate_id_list(
    items: &[String],
    self_id: &str,
    field: &str,
    self_reason: &str,
) -> Result<(), ModError> {
    for item in items {
        if !is_safe_id(item) {
            return Err(ModError::config(format!("{field} 里的 id 不合规：{item}")));
        }
        if item == self_id {
            return Err(ModError::config(format!(
                "{field} 不能{self_reason}：{self_id}"
            )));
        }
    }
    let mut dedup: Vec<&str> = items.iter().map(String::as_str).collect();
    dedup.sort_unstable();
    dedup.dedup();
    if dedup.len() != items.len() {
        return Err(ModError::config(format!("{field} 里有重复项")));
    }
    Ok(())
}

fn validate_capabilities(caps: &[String]) -> Result<(), ModError> {
    for cap in caps {
        if !VALID_CAPABILITIES.contains(&cap.as_str()) {
            return Err(ModError::config(format!(
                "capabilities 里有不支持的标签：{cap}"
            )));
        }
    }
    let mut dedup: Vec<&str> = caps.iter().map(String::as_str).collect();
    dedup.sort_unstable();
    dedup.dedup();
    if dedup.len() != caps.len() {
        return Err(ModError::config("capabilities 里有重复项"));
    }
    Ok(())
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
    let text =
        read_small_text(&path, MAX_MANIFEST_BYTES, "，不是 mod 目录").map_err(ModError::config)?;
    Manifest::parse(&text)
}

#[cfg(test)]
mod cases;
