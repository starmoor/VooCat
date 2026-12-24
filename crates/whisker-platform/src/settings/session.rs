//! 设置面板的扩展会话数据：猫名读写、按实例改名、删除实例请求暂存、模型列表拉取、Mod 管理、Token 用量与软件更新回调。

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use whisker_core::{behavior::WanderFrequency, event::WeatherKind};

use super::{
    ModEntryView, ModHandler, ShadowStyleSetting, TokenUsageLoader, UpdateConfigView,
    UpdateHandler, UpdateProgressReporter, WeatherModeSetting,
};

/// 设置面板内非关键项（外观、小猫大小、配饰、微天气、声音、行为、专注预设、调试菜单）的即时生效快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveSettingsPatch {
    pub volume: u8,
    pub muted: bool,
    pub autostart: bool,
    pub wander: WanderFrequency,
    pub do_not_disturb: bool,
    pub shadow_style: ShadowStyleSetting,
    pub pomodoro_focus_mins: u16,
    pub pomodoro_break_mins: u16,
    pub accessory: String,
    pub bubble_skin: String,
    pub moonlight_tint: bool,
    pub ui_theme: String,
    pub pet_scale_pct: u16,
    pub weather_mode: WeatherModeSetting,
    pub weather_manual: WeatherKind,
    pub weather_city: String,
    pub ambient_sound: String,
    pub ambient_volume: u8,
    pub ambient_follow_pomodoro: bool,
    pub show_debug_menu: bool,
}

/// 设置面板向运行时请求拉取可用模型列表时的表单参数。
#[derive(Clone, PartialEq, Eq)]
pub struct ModelListRequest {
    pub provider: String,
    pub base_url: String,
    pub api_key: String,
}

impl std::fmt::Debug for ModelListRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelListRequest")
            .field("provider", &self.provider)
            .field("base_url", &self.base_url)
            .field("api_key", &"<隐去>")
            .finish()
    }
}

/// 供设置面板在后台线程调用的模型列表拉取回调（打开面板前由运行时注入、关闭后清空）。
pub type ModelListFetcher =
    Arc<dyn Fn(ModelListRequest) -> Result<Vec<String>, String> + Send + Sync>;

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
    /// 面板打开期间是否触发过 Mod 启停、重载、卸载或导入（关闭后需重载运行态 Mod）。
    pub mods_reload_requested: bool,
    /// 打开面板前由运行时注入的当前熬夜就寝时间（`HH:MM`，`None` 表示关闭）。
    pub bedtime_hhmm: Option<String>,
    /// 用户点保存后交回运行时的就寝时间变更（外层 `None` 表示未提交保存）。
    pub new_bedtime_hhmm: Option<Option<String>>,
}

struct SessionState {
    next_token: u64,
    active_token: u64,
    extras: SettingsExtras,
}

static SESSION_EXTRAS: Mutex<SessionState> = Mutex::new(SessionState {
    next_token: 0,
    active_token: 0,
    extras: SettingsExtras {
        cat_name: String::new(),
        new_cat_name: None,
        delete_instance_ids: Vec::new(),
        instance_names: Vec::new(),
        renamed_instances: Vec::new(),
        mods_reload_requested: false,
        bedtime_hhmm: None,
        new_bedtime_hhmm: None,
    },
});

static MODEL_FETCHER: Mutex<Option<ModelListFetcher>> = Mutex::new(None);
static INITIAL_MODS: Mutex<Vec<ModEntryView>> = Mutex::new(Vec::new());
static MOD_HANDLER: Mutex<Option<ModHandler>> = Mutex::new(None);
static TOKEN_USAGE_LOADER: Mutex<Option<TokenUsageLoader>> = Mutex::new(None);
static UPDATE_CONFIG: Mutex<UpdateConfigView> = Mutex::new(UpdateConfigView {
    current_version: String::new(),
    default_url: String::new(),
    custom_url: String::new(),
    auto_check: true,
});
static UPDATE_HANDLER: Mutex<Option<UpdateHandler>> = Mutex::new(None);
static UPDATE_PROGRESS: Mutex<Option<UpdateProgressReporter>> = Mutex::new(None);
static UPDATE_CANCELLED: AtomicBool = AtomicBool::new(false);
static LIVE_PATCH: Mutex<Option<LiveSettingsPatch>> = Mutex::new(None);

/// 提交一份即时生效设置快照（高频拖动时自动覆盖合并为最新状态）。
pub fn push_live_patch(patch: LiveSettingsPatch) {
    if let Ok(mut guard) = LIVE_PATCH.lock() {
        *guard = Some(patch);
    }
}

/// 主循环每帧取走待应用的即时生效设置快照。
pub fn take_live_patch() -> Option<LiveSettingsPatch> {
    LIVE_PATCH.lock().ok().and_then(|mut g| g.take())
}

/// 打开设置面板前由运行时注入当前猫名并清空上一轮遗留扩展项与回调。
pub fn begin_session(cat_name: String) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        let next = guard.next_token.wrapping_add(1).max(1);
        guard.next_token = next;
        guard.active_token = next;
        guard.extras = SettingsExtras {
            cat_name,
            new_cat_name: None,
            delete_instance_ids: Vec::new(),
            instance_names: Vec::new(),
            renamed_instances: Vec::new(),
            mods_reload_requested: false,
            bedtime_hhmm: None,
            new_bedtime_hhmm: None,
        };
    }
    set_model_fetcher(None);
    set_initial_mods(Vec::new());
    set_mod_handler(None);
    set_token_usage_loader(None);
    set_update_config(UpdateConfigView::default());
    set_update_handler(None);
    let _ = take_live_patch();
}

/// 注入或清除设置面板使用的模型列表拉取回调。
pub fn set_model_fetcher(fetcher: Option<ModelListFetcher>) {
    if let Ok(mut guard) = MODEL_FETCHER.lock() {
        *guard = fetcher;
    }
}

/// 读取当前会话注入的模型列表拉取回调（克隆 `Arc` 后立即释放锁，可在后台线程安全调用）。
pub fn model_fetcher() -> Option<ModelListFetcher> {
    MODEL_FETCHER.lock().ok().and_then(|g| g.clone())
}

/// 注入打开设置面板时首帧展示的 Mod 列表快照。
pub fn set_initial_mods(mods: Vec<ModEntryView>) {
    if let Ok(mut guard) = INITIAL_MODS.lock() {
        *guard = mods;
    }
}

/// 读取当前会话注入的初始 Mod 列表快照。
pub fn initial_mods() -> Vec<ModEntryView> {
    INITIAL_MODS.lock().map(|g| g.clone()).unwrap_or_default()
}

/// 注入或清除设置面板使用的 Mod 管理回调。
pub fn set_mod_handler(handler: Option<ModHandler>) {
    if let Ok(mut guard) = MOD_HANDLER.lock() {
        *guard = handler;
    }
}

/// 读取当前会话注入的 Mod 管理回调（克隆 `Arc` 后立即释放锁，可在后台线程安全调用）。
pub fn mod_handler() -> Option<ModHandler> {
    MOD_HANDLER.lock().ok().and_then(|g| g.clone())
}

/// 返回当前活跃设置会话的单调递增令牌；无活跃会话时返回 `0`。
pub fn current_session_token() -> u64 {
    SESSION_EXTRAS.lock().map(|g| g.active_token).unwrap_or(0)
}

/// 仅当 `token` 非零且等于当前活跃设置会话令牌时，标记关闭面板后需要重载运行态 Mod。
pub fn mark_mods_reload_requested_for(token: u64) -> bool {
    if token == 0 {
        return false;
    }
    SESSION_EXTRAS
        .lock()
        .map(|mut guard| {
            if guard.active_token == token {
                guard.extras.mods_reload_requested = true;
                true
            } else {
                false
            }
        })
        .unwrap_or(false)
}

/// 标记本轮设置会话期间已修改过 Mod 状态，关闭面板后需要重载运行态 Mod。
pub fn mark_mods_reload_requested() {
    let _ = mark_mods_reload_requested_for(current_session_token());
}

/// 注入或清除设置面板使用的 Token 用量统计加载回调。
pub fn set_token_usage_loader(loader: Option<TokenUsageLoader>) {
    if let Ok(mut guard) = TOKEN_USAGE_LOADER.lock() {
        *guard = loader;
    }
}

/// 读取当前会话注入的 Token 用量统计加载回调。
pub fn token_usage_loader() -> Option<TokenUsageLoader> {
    TOKEN_USAGE_LOADER.lock().ok().and_then(|g| g.clone())
}

/// 打开设置面板前由运行时注入全部已知实例的当前猫名列表。
pub fn set_instance_names(names: Vec<(String, String)>) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        guard.extras.instance_names = names;
    }
}

/// 供平台设置面板读取指定实例的当前猫名。
pub fn instance_cat_name(id: &str) -> Option<String> {
    SESSION_EXTRAS.lock().ok().and_then(|g| {
        g.extras
            .instance_names
            .iter()
            .find(|(inst_id, _)| inst_id == id)
            .map(|(_, name)| name.clone())
    })
}

/// 供平台设置面板在「实例管理」改名后同步更新缓存并登记待运行时热更新的改名记录。
pub fn set_instance_cat_name(id: String, name: String) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        if let Some((_, existing)) = guard
            .extras
            .instance_names
            .iter_mut()
            .find(|(k, _)| *k == id)
        {
            *existing = name.clone();
        } else {
            guard.extras.instance_names.push((id.clone(), name.clone()));
        }
        if let Some((_, existing)) = guard
            .extras
            .renamed_instances
            .iter_mut()
            .find(|(k, _)| *k == id)
        {
            *existing = name;
        } else {
            guard.extras.renamed_instances.push((id, name));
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
        .map(|g| g.extras.cat_name.clone())
        .unwrap_or_default()
}

/// 供平台设置面板在点“保存”时写回用户修改后的猫名。
pub fn set_new_cat_name(name: Option<String>) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        guard.extras.new_cat_name = name;
    }
}

/// 打开设置面板前由运行时注入当前熬夜就寝时间（`HH:MM` 或 `None`）。
pub fn set_bedtime_hhmm(val: Option<String>) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        guard.extras.bedtime_hhmm = val;
    }
}

/// 供平台设置面板读取当前熬夜就寝时间以初始化输入框。
pub fn current_bedtime_hhmm() -> Option<String> {
    SESSION_EXTRAS
        .lock()
        .ok()
        .and_then(|g| g.extras.bedtime_hhmm.clone())
}

/// 供平台设置面板在点“保存”时交回用户编辑后的熬夜就寝时间。
pub fn set_new_bedtime_hhmm(val: Option<String>) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock() {
        guard.extras.new_bedtime_hhmm = Some(val);
    }
}

/// 供平台设置面板在用户二次确认删除实例后登记待运行时处理的实例 ID（如当前实例或运行中实例）。
pub fn push_delete_instance(id: String) {
    if let Ok(mut guard) = SESSION_EXTRAS.lock()
        && !guard.extras.delete_instance_ids.contains(&id)
    {
        guard.extras.delete_instance_ids.push(id);
    }
}

/// 注入打开设置面板时展示的当前软件更新配置快照。
pub fn set_update_config(cfg: UpdateConfigView) {
    if let Ok(mut guard) = UPDATE_CONFIG.lock() {
        *guard = cfg;
    }
}

/// 读取当前会话注入的软件更新配置快照。
pub fn update_config() -> UpdateConfigView {
    UPDATE_CONFIG.lock().map(|g| g.clone()).unwrap_or_default()
}

/// 注入或清除设置面板使用的软件更新回调。
pub fn set_update_handler(handler: Option<UpdateHandler>) {
    if let Ok(mut guard) = UPDATE_HANDLER.lock() {
        *guard = handler;
    }
}

/// 读取当前会话注入的软件更新回调。
pub fn update_handler() -> Option<UpdateHandler> {
    UPDATE_HANDLER.lock().ok().and_then(|g| g.clone())
}

/// 注册或清除后台更新实时进度回调（供设置面板接收连接、下载百分比/速度与校验阶段文案）。
pub fn set_update_progress_reporter(reporter: Option<UpdateProgressReporter>) {
    if let Ok(mut guard) = UPDATE_PROGRESS.lock() {
        *guard = reporter;
    }
}

/// 向当前打开的设置面板上报一条更新阶段/下载进度文案（无注册回调时静默忽略）。
pub fn report_update_progress(status: impl Into<String>) {
    let reporter = UPDATE_PROGRESS.lock().ok().and_then(|g| g.clone());
    if let Some(cb) = reporter {
        cb(status.into());
    }
}

/// 重置更新下载取消标志（在启动新一轮下载前调用）。
pub fn reset_update_cancel() {
    UPDATE_CANCELLED.store(false, Ordering::Release);
}

/// 请求取消当前正在进行的更新下载。
pub fn request_update_cancel() {
    UPDATE_CANCELLED.store(true, Ordering::Release);
}

/// 查询当前更新下载是否已被用户请求取消。
pub fn is_update_cancelled() -> bool {
    UPDATE_CANCELLED.load(Ordering::Acquire)
}

/// 设置面板关闭后由运行时取走并重置本轮扩展会话数据，同时清除全部会话回调与快照。
/// 注：不清空 `UPDATE_PROGRESS` 与 `UPDATE_CANCELLED`，保证关窗期间后台下载仍可推进状态供重开面板回显。
pub fn take_session() -> SettingsExtras {
    set_model_fetcher(None);
    set_initial_mods(Vec::new());
    set_mod_handler(None);
    set_token_usage_loader(None);
    set_update_config(UpdateConfigView::default());
    set_update_handler(None);
    let _ = take_live_patch();
    SESSION_EXTRAS
        .lock()
        .map(|mut g| {
            g.active_token = 0;
            std::mem::take(&mut g.extras)
        })
        .unwrap_or_default()
}
