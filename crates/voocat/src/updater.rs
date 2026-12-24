//! 自动更新模块：支持自定义更新链接（GitHub 仓库地址 / Releases API / 自定义 JSON 清单）、SHA-256 校验与 Windows 单文件热替换。
//! 子模块导航：下载校验与热替换 `install`、偏好持久化 `prefs`、SHA-256 摘要 `sha256`、ZIP 解包 `zip_extract`。

mod install;
mod prefs;
mod sha256;
#[cfg(test)]
mod tests;
mod zip_extract;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde::Deserialize;
use whisker_core::paths::AppDirs;
use whisker_platform::settings::{
    UpdateAction, UpdateActionOutcome, UpdateCheckOutcome, UpdateConfigView, UpdateReleaseInfo,
};

pub(crate) use install::{RELAUNCH_ENV_FLAG, cleanup_old_binary};
pub(crate) use prefs::{UpdatePrefs, load as load_prefs};

/// 当前编译版本号（来自工作区 `Cargo.toml`）。
pub(crate) const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 编译期可选自定义默认更新源（未注入时默认指向官方 GitHub Releases）。
const COMPILE_TIME_UPDATE_URL: Option<&str> = option_env!("VOOCAT_UPDATE_URL");
const DEFAULT_GITHUB_OWNER: &str = "starmoor";
const DEFAULT_GITHUB_REPO: &str = "VooCat";

const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_JSON_BYTES: usize = 2 * 1024 * 1024;
const USER_AGENT: &str = concat!("VooCat/", env!("CARGO_PKG_VERSION"));
const GITHUB_HOST: &str = "github.com";
const GITHUB_API_HOST: &str = "api.github.com";

/// 校验远端链接仅允许 `https://` / `http://`，且不含空白或控制字符。
pub(crate) fn is_valid_http_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return false;
    };
    matches!(scheme, "https" | "http")
        && !rest.is_empty()
        && !rest.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// 官方 GitHub Releases 默认地址（同时作为自定义编译期镜像源不可达时的兜底源）。
pub(crate) fn github_default_update_url() -> String {
    format!(
        "{}://{GITHUB_HOST}/{DEFAULT_GITHUB_OWNER}/{DEFAULT_GITHUB_REPO}/releases/latest",
        "https"
    )
}

/// 返回默认更新源地址：优先使用编译期 `VOOCAT_UPDATE_URL`，否则回退 `starmoor/VooCat` 的 GitHub Releases。
pub(crate) fn default_update_url() -> String {
    if let Some(url) = COMPILE_TIME_UPDATE_URL {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    github_default_update_url()
}

/// 根据用户输入与编译期默认源生成有序检查候选列表：
/// - 用户显式填写 `custom_url` 时仅检查该自定义源；
/// - 留空走默认源且编译期注入了镜像源时，优先检查镜像源，失败后自动回退官方 GitHub Releases。
pub(crate) fn build_update_candidates(
    custom_url: &str,
    compile_time_url: Option<&str>,
) -> Result<Vec<String>, String> {
    let trimmed = custom_url.trim();
    if !trimmed.is_empty() {
        return Ok(vec![normalize_update_url(trimmed)?]);
    }
    let github_api = normalize_update_url(&github_default_update_url())?;
    let Some(mirror_raw) = compile_time_url.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(vec![github_api]);
    };
    let mirror = normalize_update_url(mirror_raw)?;
    if mirror == github_api {
        Ok(vec![github_api])
    } else {
        Ok(vec![mirror, github_api])
    }
}

/// 构建设置面板「软件更新」页初始配置快照。
pub(crate) fn build_config_view(dirs: &AppDirs) -> UpdateConfigView {
    let p = prefs::load(dirs);
    UpdateConfigView {
        current_version: CURRENT_VERSION.to_string(),
        default_url: default_update_url(),
        custom_url: p.custom_url,
        auto_check: p.auto_check,
    }
}

/// 归一化用户输入的更新链接：
/// - 留空时回退默认更新源（默认 `starmoor/VooCat` 的 GitHub Releases）；
/// - 填入 GitHub 仓库地址（含可选 `.git`、`/releases`、`/releases/latest`）时自动转换为 Releases API 地址；
/// - 其他 `https://` 或 `http://` 链接原样保留（支持镜像、自托管 API 或自定义 `latest.json` 清单）。
pub(crate) fn normalize_update_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let owned_default;
    let effective = if trimmed.is_empty() {
        owned_default = default_update_url();
        owned_default.as_str()
    } else {
        trimmed
    };
    if !is_valid_http_url(effective) {
        return Err("更新链接必须以 https:// 或 http:// 开头且不能含空白字符".to_string());
    }
    let Some((_, rest)) = effective.split_once("://") else {
        return Err("更新链接必须以 https:// 或 http:// 开头".to_string());
    };
    let host_and_path = rest.split(['?', '#']).next().unwrap_or("");
    if let Some((host, path)) = host_and_path.split_once('/')
        && host.eq_ignore_ascii_case(GITHUB_HOST)
    {
        let mut segs = path.split('/').filter(|s| !s.is_empty());
        if let (Some(owner), Some(repo_raw)) = (segs.next(), segs.next()) {
            let repo = repo_raw.strip_suffix(".git").unwrap_or(repo_raw);
            let tail: Vec<&str> = segs.collect();
            let is_repo_or_releases =
                tail.is_empty() || tail == ["releases"] || tail == ["releases", "latest"];
            if is_repo_or_releases && !owner.is_empty() && !repo.is_empty() {
                return Ok(format!(
                    "https://{GITHUB_API_HOST}/repos/{owner}/{repo}/releases/latest"
                ));
            }
        }
    }
    Ok(effective.to_string())
}

/// 规范化版本号字符串（去掉前导 `v` / `V` 与首尾空白）。
pub(crate) fn normalize_version(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).trim().to_string()
}

/// 判断 `latest` 是否严格新于 `current`（按 SemVer 2.0.0 规则比较 `MAJOR.MINOR.PATCH[-prerelease]`）。
pub(crate) fn is_newer_version(current: &str, latest: &str) -> bool {
    let Some(cur) = parse_semver(current) else {
        return false;
    };
    let Some(lat) = parse_semver(latest) else {
        return false;
    };
    if lat.core != cur.core {
        return lat.core > cur.core;
    }
    match (&cur.pre, &lat.pre) {
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (Some(a), Some(b)) => compare_prerelease(b, a) == std::cmp::Ordering::Greater,
        (None, None) => false,
    }
}

/// 按 SemVer 2.0.0 §11.4 逐段比较预发布标识（纯数字段按数值比较，数字段小于字母段，短序列小于长序列）。
fn compare_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut a_it = a.split('.');
    let mut b_it = b.split('.');
    loop {
        match (a_it.next(), b_it.next()) {
            (Some(x), Some(y)) => {
                let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(nx), Ok(ny)) => nx.cmp(&ny),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (None, None) => return Ordering::Equal,
        }
    }
}

struct Semver {
    core: (u64, u64, u64),
    pre: Option<String>,
}

fn parse_semver(raw: &str) -> Option<Semver> {
    let clean = normalize_version(raw);
    let clean = clean.split('+').next()?;
    let (core_part, pre_part) = match clean.split_once('-') {
        Some((c, p)) => (c, Some(p.to_string())),
        None => (clean, None),
    };
    let mut nums = core_part.split('.');
    let major: u64 = nums.next()?.parse().ok()?;
    let minor: u64 = nums.next().unwrap_or("0").parse().ok()?;
    let patch: u64 = nums.next().unwrap_or("0").parse().ok()?;
    if nums.next().is_some() {
        return None;
    }
    Some(Semver {
        core: (major, minor, patch),
        pre: pre_part.filter(|s| !s.is_empty()),
    })
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Deserialize)]
struct ReleasePayload {
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    tag_name: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    page_url: Option<String>,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    sha256_url: Option<String>,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

/// 解析 GitHub Releases API（单对象或列表数组）或自定义 JSON 清单，与当前版本号比对。
pub(crate) fn parse_release_response(
    json_text: &str,
    current_version: &str,
) -> Result<UpdateCheckOutcome, String> {
    let trimmed = json_text.trim();
    let payload = if trimmed.starts_with('[') {
        let list: Vec<ReleasePayload> =
            serde_json::from_str(trimmed).map_err(|e| format!("更新列表 JSON 解析失败：{e}"))?;
        let Some(first) = list.into_iter().find(|r| !r.draft) else {
            let cur = normalize_version(current_version);
            return Ok(UpdateCheckOutcome::UpToDate {
                current_version: cur.clone(),
                latest_version: cur,
            });
        };
        first
    } else {
        serde_json::from_str(trimmed).map_err(|e| format!("更新信息 JSON 解析失败：{e}"))?
    };

    let raw_ver = payload
        .tag_name
        .as_deref()
        .or(payload.version.as_deref())
        .map(normalize_version)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "更新响应中缺少版本号字段（tag_name / version）".to_string())?;

    if !is_newer_version(current_version, &raw_ver) {
        return Ok(UpdateCheckOutcome::UpToDate {
            current_version: normalize_version(current_version),
            latest_version: raw_ver,
        });
    }

    let (download_url, sha256_url, asset_size) = if let Some(direct) = payload
        .download_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        (direct.to_string(), payload.sha256_url.clone(), payload.size)
    } else {
        pick_windows_asset(&payload.assets)
            .ok_or_else(|| format!("新版本 v{raw_ver} 尚未附带 Windows 安装包（.zip / .exe）"))?
    };

    if !is_valid_http_url(&download_url) {
        return Err("更新响应中的下载地址无效（仅支持 https:// 或 http://）".to_string());
    }
    let sha256_url = match sha256_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(url) if is_valid_http_url(url) => Some(url.to_string()),
        Some(_) => {
            return Err("更新响应中的校验文件地址无效（仅支持 https:// 或 http://）".to_string());
        }
        None => None,
    };

    let notes = payload
        .notes
        .or(payload.body)
        .unwrap_or_default()
        .trim()
        .to_string();
    let page_url = payload
        .page_url
        .or(payload.html_url)
        .map(|s| s.trim().to_string())
        .filter(|s| is_valid_http_url(s));

    Ok(UpdateCheckOutcome::Available(UpdateReleaseInfo {
        version: raw_ver,
        notes,
        download_url,
        sha256_url,
        inline_sha256: payload
            .sha256
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        page_url,
        asset_size,
    }))
}

fn pick_windows_asset(assets: &[GithubAsset]) -> Option<(String, Option<String>, Option<u64>)> {
    let is_win_zip = |name: &str| {
        let lower = name.to_ascii_lowercase();
        lower.ends_with(".zip") && (lower.contains("windows") || lower.contains("win"))
    };
    let is_any_zip = |name: &str| name.to_ascii_lowercase().ends_with(".zip");
    let is_exe = |name: &str| name.to_ascii_lowercase().ends_with(".exe");

    let primary = assets
        .iter()
        .find(|a| is_win_zip(&a.name))
        .or_else(|| assets.iter().find(|a| is_any_zip(&a.name)))
        .or_else(|| assets.iter().find(|a| is_exe(&a.name)))?;

    let sha_asset = assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower.ends_with(".sha256") || lower.ends_with(".sha256.txt")
    });

    Some((
        primary.browser_download_url.clone(),
        sha_asset.map(|a| a.browser_download_url.clone()),
        primary.size,
    ))
}

/// 当 GitHub `/releases/latest` 返回 404（常见于尚无正式版、仅有 Pre-release）时，
/// 生成回退的 `/releases?per_page=10` 列表地址。
pub(crate) fn releases_list_fallback_url(url: &str) -> Option<String> {
    let base = url.split(['?', '#']).next().unwrap_or(url);
    let prefix = base.strip_suffix("/releases/latest")?;
    Some(format!("{prefix}/releases?per_page=10"))
}

enum FetchJsonError {
    NotFound,
    Other(String),
}

fn fetch_json_body(agent: &ureq::Agent, url: &str) -> Result<String, FetchJsonError> {
    use std::io::Read as _;
    let resp = agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json, application/json")
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(404) => FetchJsonError::NotFound,
            other => FetchJsonError::Other(other.to_string()),
        })?;
    let mut out = Vec::new();
    let mut limited = resp
        .into_body()
        .into_reader()
        .take((MAX_JSON_BYTES + 1) as u64);
    limited
        .read_to_end(&mut out)
        .map_err(|e| FetchJsonError::Other(format!("读取响应失败：{e}")))?;
    if out.len() > MAX_JSON_BYTES {
        return Err(FetchJsonError::Other(format!(
            "更新清单体积超出上限（{} MB）",
            MAX_JSON_BYTES / (1024 * 1024)
        )));
    }
    String::from_utf8(out)
        .map_err(|e| FetchJsonError::Other(format!("更新清单不是有效 UTF-8：{e}")))
}

fn fetch_single_source(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    match fetch_json_body(agent, url) {
        Ok(b) => Ok(b),
        Err(FetchJsonError::NotFound) => {
            if let Some(fallback_url) = releases_list_fallback_url(url) {
                fetch_json_body(agent, &fallback_url).map_err(|e| match e {
                    FetchJsonError::NotFound => {
                        "请求更新源失败：404（仓库不存在或为私有仓库）".to_string()
                    }
                    FetchJsonError::Other(msg) => format!("请求更新源失败：{msg}"),
                })
            } else {
                Err("请求更新源失败：404（目标地址不存在）".to_string())
            }
        }
        Err(FetchJsonError::Other(msg)) => Err(format!("请求更新源失败：{msg}")),
    }
}

/// 向指定更新源（空串走默认源；若编译期注入镜像源则镜像优先、失败自动回退 GitHub）发起检查请求。
pub(crate) fn check_for_updates(custom_url: &str) -> Result<UpdateCheckOutcome, String> {
    let candidates = build_update_candidates(custom_url, COMPILE_TIME_UPDATE_URL)?;
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(CHECK_TIMEOUT))
        .build()
        .new_agent();
    let mut last_err = None;
    for (idx, url) in candidates.iter().enumerate() {
        if idx == 0 {
            whisker_platform::settings::report_update_progress("正在连接更新源检查新版本…");
        } else {
            whisker_platform::settings::report_update_progress(
                "主更新源暂不可达，正在切换官方源重试…",
            );
        }
        match fetch_single_source(&agent, url)
            .and_then(|body| parse_release_response(&body, CURRENT_VERSION))
        {
            Ok(outcome) => return Ok(outcome),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| "未能连接到任何更新源".to_string()))
}

/// 处理设置面板「软件更新」页发来的所有更新动作。
pub(crate) fn handle_action(
    dirs: &AppDirs,
    instance_id: &str,
    quit_flag: &Arc<AtomicBool>,
    action: UpdateAction,
) -> Result<UpdateActionOutcome, String> {
    match action {
        UpdateAction::SaveConfig {
            custom_url,
            auto_check,
        } => {
            let trimmed = custom_url.trim().to_string();
            if !trimmed.is_empty() {
                let _ = normalize_update_url(&trimmed)?;
            }
            let next = UpdatePrefs {
                auto_check,
                custom_url: trimmed,
            };
            prefs::save(dirs, &next).map_err(|e| format!("保存更新配置失败：{e}"))?;
            Ok(UpdateActionOutcome::ConfigSaved)
        }
        UpdateAction::CheckNow { custom_url } => {
            let outcome = check_for_updates(&custom_url)?;
            Ok(UpdateActionOutcome::Checked(outcome))
        }
        UpdateAction::DownloadAndInstall {
            version,
            download_url,
            sha256_url,
            inline_sha256,
        } => match install::install_and_relaunch(
            dirs,
            instance_id,
            &version,
            &download_url,
            sha256_url.as_deref(),
            inline_sha256.as_deref(),
        )? {
            install::InstallOutcome::Installed { restart_requested } => {
                if restart_requested {
                    quit_flag.store(true, Ordering::Release);
                }
                Ok(UpdateActionOutcome::Installed {
                    version,
                    restart_requested,
                })
            }
            install::InstallOutcome::Cancelled => Ok(UpdateActionOutcome::Cancelled),
        },
    }
}
