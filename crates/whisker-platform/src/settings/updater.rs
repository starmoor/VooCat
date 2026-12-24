//! 设置面板「软件更新」页的数据契约：自定义更新源配置、检查结果与异步下载安装回调。

use std::sync::Arc;

/// 打开设置面板时注入的当前版本与更新源配置快照。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateConfigView {
    /// 当前运行版本号（不含 `v` 前缀，如 `"0.1.0"`）。
    pub current_version: String,
    /// 内置默认更新源（GitHub Releases API 地址）。
    pub default_url: String,
    /// 用户自定义更新链接（空串表示使用默认源）。
    pub custom_url: String,
    /// 是否在启动后延迟静默检查更新。
    pub auto_check: bool,
}

/// 发现新版本时的发布包元信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateReleaseInfo {
    /// 远端最新版本号（已归一化去除前导 `v`）。
    pub version: String,
    /// 发行说明正文（可为空）。
    pub notes: String,
    /// 可下载的 Windows 压缩包或可执行文件直链。
    pub download_url: String,
    /// 可选 `.sha256` 校验文件直链。
    pub sha256_url: Option<String>,
    /// 可选内联 SHA-256 十六进制摘要（自定义 JSON 清单场景）。
    pub inline_sha256: Option<String>,
    /// 浏览器可打开的发布详情页链接。
    pub page_url: Option<String>,
    /// 安装包字节大小（未知时为 `None`）。
    pub asset_size: Option<u64>,
}

/// 检查更新的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    /// 当前已是最新版本。
    UpToDate {
        current_version: String,
        latest_version: String,
    },
    /// 发现可升级的新版本。
    Available(UpdateReleaseInfo),
}

/// 设置面板发往运行时的更新操作指令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateAction {
    /// 保存更新源与启动自动检查配置。
    SaveConfig {
        custom_url: String,
        auto_check: bool,
    },
    /// 立即向指定链接（空串走默认源）检查新版本。
    CheckNow { custom_url: String },
    /// 下载、校验并替换当前可执行文件，随后拉起新版本进程。
    DownloadAndInstall {
        version: String,
        download_url: String,
        sha256_url: Option<String>,
        inline_sha256: Option<String>,
    },
}

/// 更新操作执行结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateActionOutcome {
    /// 配置已落盘保存。
    ConfigSaved,
    /// 检查完成。
    Checked(UpdateCheckOutcome),
    /// 新版本已下载校验并就位，准备重启生效。
    Installed {
        version: String,
        restart_requested: bool,
    },
    /// 下载已被用户主动取消。
    Cancelled,
}

/// 供设置面板在后台线程调用的更新处理回调（打开面板前由运行时注入、关闭后清空）。
pub type UpdateHandler =
    Arc<dyn Fn(UpdateAction) -> Result<UpdateActionOutcome, String> + Send + Sync>;

/// 供后台更新线程向设置面板推送阶段与下载进度的实时回调（由平台层注册、完成后清空）。
pub type UpdateProgressReporter = Arc<dyn Fn(String) + Send + Sync>;
