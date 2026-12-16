//! 首次开箱的平台交互窗抽象：第三幕取名输入框、第四幕呼叫喵星表单，不碰 OS 类型。

use whisker_core::geom::Point;

/// 第四幕呼叫喵星表单的模型列表异步获取状态快照。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OnboardModelsState {
    /// 每次状态变更单调递增的修订号，避免平台层用旧快照覆盖刚发起的请求或切换状态。
    pub seq: u64,
    pub loading: bool,
    pub models: Vec<String>,
    pub hint: String,
}

/// 平台层开箱输入窗当前应该显示什么模式。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum OnboardUiMode {
    #[default]
    Hidden,
    /// 第三幕：鱼形铭牌取名条。不在同步时回写输入框文本，避免打断空格或中文输入法选字。
    Nameplate {
        hint: String,
        /// 宠物窗口左上角在屏幕上的物理坐标，用来把输入条停在窗口上方。
        anchor: Point,
    },
    /// 第四幕：呼叫喵星表单（选星球、填 key、自定义地址与模型）。
    Call {
        busy: bool,
        ask_keep: bool,
        hint: String,
        anchor: Point,
        models: OnboardModelsState,
    },
}

/// 用户在原生开箱输入窗里触发的交互动作。
#[derive(Clone, PartialEq, Eq)]
pub enum OnboardUiAction {
    NameFocus,
    NameComposeTick,
    NameChanged(String),
    NameConfirm(String),
    NameSkip,
    CallSubmit {
        planet: String,
        key: String,
        base_url: String,
        model: String,
    },
    /// 在第四幕点击「获取」按钮，按当前表单参数在后台拉取模型列表。
    CallFetchModels {
        planet: String,
        key: String,
        base_url: String,
    },
    /// 在第四幕切换供应商分段控件，用于清理旧的候选模型列表并作废在途请求。
    CallPlanetChanged,
    CallKeep,
    CallSkip,
}

impl std::fmt::Debug for OnboardUiAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OnboardUiAction::NameFocus => f.write_str("NameFocus"),
            OnboardUiAction::NameComposeTick => f.write_str("NameComposeTick"),
            OnboardUiAction::NameChanged(s) => f.debug_tuple("NameChanged").field(s).finish(),
            OnboardUiAction::NameConfirm(s) => f.debug_tuple("NameConfirm").field(s).finish(),
            OnboardUiAction::NameSkip => f.write_str("NameSkip"),
            OnboardUiAction::CallSubmit {
                planet,
                base_url,
                model,
                ..
            } => f
                .debug_struct("CallSubmit")
                .field("planet", planet)
                .field("key", &"<隐去>")
                .field("base_url", base_url)
                .field("model", model)
                .finish(),
            OnboardUiAction::CallFetchModels {
                planet, base_url, ..
            } => f
                .debug_struct("CallFetchModels")
                .field("planet", planet)
                .field("key", &"<隐去>")
                .field("base_url", base_url)
                .finish(),
            OnboardUiAction::CallPlanetChanged => f.write_str("CallPlanetChanged"),
            OnboardUiAction::CallKeep => f.write_str("CallKeep"),
            OnboardUiAction::CallSkip => f.write_str("CallSkip"),
        }
    }
}
