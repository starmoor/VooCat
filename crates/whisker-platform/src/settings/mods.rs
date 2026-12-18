//! 设置面板 Mod 加载列表的数据契约、操作请求枚举与列表行格式化辅助。

use std::sync::Arc;

/// 设置面板中展示的单个 Mod 条目（覆盖内置与外部 Mod）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModEntryView {
    pub id: String,
    pub name: String,
    pub version: String,
    /// `true` 表示随程序编入的内置 Mod，`false` 表示 `mods/` 目录中的外部 Mod。
    pub bundled: bool,
    /// 当前是否处于启用状态（无 `.disabled` 停用标记且未因加载/运行异常停用）。
    pub enabled: bool,
    /// 加载失败或运行期被自动停用时的简短中文原因；正常启用或手动停用时为 `None`。
    pub error: Option<String>,
}

impl ModEntryView {
    /// 返回面向用户的来源标签。
    pub const fn source_label(&self) -> &'static str {
        if self.bundled { "内置" } else { "外部" }
    }

    /// 返回面向用户的状态标签。
    pub const fn status_label(&self) -> &'static str {
        if self.error.is_some() {
            "异常"
        } else if self.enabled {
            "已启用"
        } else {
            "已停用"
        }
    }
}

/// 设置面板向运行时提交的 Mod 管理动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModAction {
    /// 刷新并返回当前完整 Mod 列表。
    List,
    /// 启用或禁用指定 Mod。
    SetDisabled { id: String, disabled: bool },
    /// 触发 Mod 重载并返回最新列表。
    Reload,
    /// 卸载指定的外部 Mod（内置 Mod 将被拒绝）。
    Uninstall { id: String },
    /// 从 `.zip` 压缩包导入 Mod；`force = false` 且同 ID 已存在时返回 `conflict = true`。
    Import { zip_path: String, force: bool },
}

/// 运行时执行 `ModAction` 后的结果快照。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModActionOutcome {
    pub mods: Vec<ModEntryView>,
    pub message: String,
    /// 导入 `.zip` 时发现同 ID Mod 已存在，提示 UI 询问用户是否覆盖重试。
    pub conflict: bool,
}

/// 供设置面板在后台线程调用的 Mod 管理回调（打开面板前由运行时注入、关闭后清空）。
pub type ModHandler = Arc<dyn Fn(ModAction) -> Result<ModActionOutcome, String> + Send + Sync>;

/// 格式化 Mod 列表单行：`名称 (id) v版本 [内置/外部 · 已启用/已停用/异常]`。
pub fn format_mod_row(entry: &ModEntryView) -> String {
    let name = entry.name.trim();
    let title = if name.is_empty() || name == entry.id {
        entry.id.clone()
    } else {
        format!("{name} ({})", entry.id)
    };
    let version = entry.version.trim();
    let ver_part = if version.is_empty() {
        String::new()
    } else if version.starts_with('v') || version.starts_with('V') {
        format!(" {version}")
    } else {
        format!(" v{version}")
    };
    format!(
        "{title}{ver_part} [{} · {}]",
        entry.source_label(),
        entry.status_label()
    )
}
