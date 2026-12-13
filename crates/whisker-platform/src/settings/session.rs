//! 设置面板的扩展会话数据：猫名读写、按实例改名与删除实例请求暂存。

/// 设置面板扩展会话数据（猫名读写、按实例改名与删除实例请求），由运行时在打开前注入、关闭后取回，
/// 保持 `SettingsView` / `SettingsPatch` 既有字段签名向后兼容。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsExtras {
    pub cat_name: String,
    pub new_cat_name: Option<String>,
    pub delete_instance_ids: Vec<String>,
    /// 打开面板前由运行时注入的各实例当前猫名 `(instance_id, cat_name)`。
    pub instance_names: Vec<(String, String)>,
    /// 面板内在「实例管理」点「改名」后登记的 `(instance_id, new_cat_name)`。
    pub renamed_instances: Vec<(String, String)>,
}

static SESSION_EXTRAS: std::sync::Mutex<SettingsExtras> = std::sync::Mutex::new(SettingsExtras {
    cat_name: String::new(),
    new_cat_name: None,
    delete_instance_ids: Vec::new(),
    instance_names: Vec::new(),
    renamed_instances: Vec::new(),
});

/// 打开设置面板前由运行时注入当前猫名并清空上一轮遗留扩展项。
pub fn begin_session(cat_name: String) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        *guard = SettingsExtras {
            cat_name,
            new_cat_name: None,
            delete_instance_ids: Vec::new(),
            instance_names: Vec::new(),
            renamed_instances: Vec::new(),
        };
    }
}

/// 打开设置面板前由运行时注入全部已知实例的当前猫名列表。
pub fn set_instance_names(names: Vec<(String, String)>) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        guard.instance_names = names;
    }
}

/// 供平台设置面板读取指定实例的当前猫名。
pub fn instance_cat_name(id: &str) -> Option<String> {
    SESSION_EXTRAS.lock().ok().and_then(|g| {
        g.instance_names
            .iter()
            .find(|(inst_id, _)| inst_id == id)
            .map(|(_, name)| name.clone())
    })
}

/// 供平台设置面板在「实例管理」改名后同步更新缓存并登记待运行时热更新的改名记录。
pub fn set_instance_cat_name(id: String, name: String) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        if let Some((_, existing)) = guard.instance_names.iter_mut().find(|(k, _)| *k == id) {
            *existing = name.clone();
        } else {
            guard.instance_names.push((id.clone(), name.clone()));
        }
        if let Some((_, existing)) = guard.renamed_instances.iter_mut().find(|(k, _)| *k == id) {
            *existing = name;
        } else {
            guard.renamed_instances.push((id, name));
        }
    }
}

/// 格式化「实例管理」列表项：`猫名 (实例ID) [当前/运行中/未运行]`，无猫名时回退 `实例ID [状态]`。
pub fn format_instance_row(
    id: &str,
    cat_name: Option<&str>,
    running: bool,
    is_self: bool,
) -> String {
    let state = if is_self {
        "当前"
    } else if running {
        "运行中"
    } else {
        "未运行"
    };
    match cat_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => format!("{name} ({id}) [{state}]"),
        None => format!("{id} [{state}]"),
    }
}

/// 供平台设置面板读取当前猫名以初始化输入框。
pub fn current_cat_name() -> String {
    SESSION_EXTRAS
        .lock()
        .map(|g| g.cat_name.clone())
        .unwrap_or_default()
}

/// 供平台设置面板在点“保存”时写回用户修改后的猫名。
pub fn set_new_cat_name(name: Option<String>) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        guard.new_cat_name = name;
    }
}

/// 供平台设置面板在用户二次确认删除实例后登记待运行时处理的实例 ID（如当前实例或运行中实例）。
pub fn push_delete_instance(id: String) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock()
        && !guard.delete_instance_ids.contains(&id)
    {
        guard.delete_instance_ids.push(id);
    }
}

/// 设置面板关闭后由运行时取走并重置本轮扩展会话数据。
pub fn take_session() -> SettingsExtras {
    SESSION_EXTRAS
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default()
}
