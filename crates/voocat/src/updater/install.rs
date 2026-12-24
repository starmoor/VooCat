//! 更新包下载、SHA-256 完整性校验、ZIP 解包与 Windows 单文件热替换重启逻辑。

use std::{
    fs,
    io::Read as _,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use whisker_core::paths::AppDirs;
use whisker_platform::settings::{is_update_cancelled, report_update_progress};

use super::{sha256, zip_extract};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);
const SHA_TIMEOUT: Duration = Duration::from_secs(20);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(120);
const MAX_DOWNLOAD_BYTES: usize = 128 * 1024 * 1024;
const USER_AGENT: &str = concat!("VooCat/", env!("CARGO_PKG_VERSION"));
pub(crate) const RELAUNCH_ENV_FLAG: &str = "VOOCAT_UPDATE_RELAUNCH";

/// 下载并安装更新的结果。
pub(crate) enum InstallOutcome {
    Installed { restart_requested: bool },
    Cancelled,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FetchError {
    Cancelled,
    Message(String),
}

impl FetchError {
    fn map_msg(self, f: impl FnOnce(String) -> String) -> Self {
        match self {
            Self::Cancelled => Self::Cancelled,
            Self::Message(m) => Self::Message(f(m)),
        }
    }
}

/// 启动时静默清理上一次自动更新遗留的 `voocat.old.exe`。
pub(crate) fn cleanup_old_binary() {
    let Ok(cur_exe) = std::env::current_exe() else {
        return;
    };
    let old_exe = old_exe_path(&cur_exe);
    if !old_exe.exists() {
        return;
    }
    let retries = if std::env::var_os(RELAUNCH_ENV_FLAG).is_some() {
        15
    } else {
        1
    };
    for attempt in 0..retries {
        if fs::remove_file(&old_exe).is_ok() || !old_exe.exists() {
            return;
        }
        if attempt + 1 < retries {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn old_exe_path(cur_exe: &Path) -> PathBuf {
    let stem = cur_exe
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("voocat");
    cur_exe.with_file_name(format!("{stem}.old.exe"))
}

fn new_exe_path(cur_exe: &Path) -> PathBuf {
    let stem = cur_exe
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("voocat");
    cur_exe.with_file_name(format!("{stem}.new.exe"))
}

/// 下载并校验更新包，提取新 `voocat.exe` 字节（同时支持 `.zip` 与直链 `.exe`）。
pub(crate) fn download_and_verify_exe(
    download_url: &str,
    sha256_url: Option<&str>,
    inline_sha256: Option<&str>,
) -> Result<Vec<u8>, FetchError> {
    if is_update_cancelled() {
        return Err(FetchError::Cancelled);
    }
    if !super::is_valid_http_url(download_url) {
        return Err(FetchError::Message(
            "更新包下载地址无效（仅支持 https:// 或 http://）".to_string(),
        ));
    }
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .build()
        .new_agent();
    let payload = fetch_bytes(&agent, download_url, MAX_DOWNLOAD_BYTES, true)
        .map_err(|e| e.map_msg(|m| format!("下载更新包失败：{m}")))?;
    if is_update_cancelled() {
        return Err(FetchError::Cancelled);
    }
    if payload.is_empty() {
        return Err(FetchError::Message("下载到的更新包为空".to_string()));
    }

    if sha256_url.is_some_and(|s| !s.trim().is_empty()) {
        report_update_progress("下载完成，正在获取 SHA-256 校验文件…");
    }
    let expected_hashes = collect_expected_hashes(sha256_url, inline_sha256)?;
    if is_update_cancelled() {
        return Err(FetchError::Cancelled);
    }
    let is_zip = payload.len() >= 4 && &payload[..4] == b"PK\x03\x04";
    report_update_progress(if is_zip {
        "下载完成，正在解压并校验 SHA-256…"
    } else {
        "下载完成，正在校验 SHA-256…"
    });
    let exe_bytes = if is_zip {
        zip_extract::extract_voocat_exe(&payload).map_err(FetchError::Message)?
    } else {
        payload.clone()
    };

    if !expected_hashes.is_empty() {
        let pkg_hash = sha256::sha256_hex(&payload);
        let exe_hash = if is_zip {
            sha256::sha256_hex(&exe_bytes)
        } else {
            pkg_hash.clone()
        };
        let matched = expected_hashes
            .iter()
            .any(|h| h.eq_ignore_ascii_case(&pkg_hash) || h.eq_ignore_ascii_case(&exe_hash));
        if !matched {
            return Err(FetchError::Message(
                "更新包 SHA-256 校验失败，已中止安装（文件可能损坏或被篡改）".to_string(),
            ));
        }
    }

    // 校验 Windows PE 魔数（MZ）防止把 HTML 错误页当成 exe 覆盖。
    if exe_bytes.len() < 2 || &exe_bytes[..2] != b"MZ" {
        return Err(FetchError::Message(
            "下载内容不是有效的 Windows 可执行文件（缺少 MZ 头）".to_string(),
        ));
    }

    Ok(exe_bytes)
}

fn collect_expected_hashes(
    sha256_url: Option<&str>,
    inline_sha256: Option<&str>,
) -> Result<Vec<String>, FetchError> {
    let mut hashes = Vec::new();
    if let Some(raw) = inline_sha256.map(str::trim).filter(|s| !s.is_empty()) {
        if !sha256::is_sha256_hex(raw) {
            return Err(FetchError::Message(
                "更新清单中的 sha256 格式无效（应为 64 位十六进制）".to_string(),
            ));
        }
        hashes.push(raw.to_ascii_lowercase());
    }
    if let Some(url) = sha256_url.map(str::trim).filter(|s| !s.is_empty()) {
        if is_update_cancelled() {
            return Err(FetchError::Cancelled);
        }
        if !super::is_valid_http_url(url) {
            return Err(FetchError::Message(
                "SHA-256 校验文件地址无效（仅支持 https:// 或 http://）".to_string(),
            ));
        }
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_global(Some(SHA_TIMEOUT))
            .build()
            .new_agent();
        let bytes = fetch_bytes(&agent, url, 64 * 1024, false)
            .map_err(|e| e.map_msg(|m| format!("下载 SHA-256 校验文件失败：{m}")))?;
        let text = String::from_utf8_lossy(&bytes);
        let parsed = sha256::parse_sha256_list(&text);
        if parsed.is_empty() {
            return Err(FetchError::Message(
                "SHA-256 校验文件中未解析出有效摘要".to_string(),
            ));
        }
        for (hex, _) in parsed {
            if !hashes.contains(&hex) {
                hashes.push(hex);
            }
        }
    }
    Ok(hashes)
}

pub(super) fn format_size_limit(max_bytes: usize) -> String {
    if max_bytes >= 1024 * 1024 {
        format!("{} MB", max_bytes / (1024 * 1024))
    } else {
        format!("{} KB", (max_bytes / 1024).max(1))
    }
}

/// 净化远端版本号用于本地暂存文件名，阻断路径穿越与非法文件名字符。
pub(super) fn sanitize_version_for_filename(version: &str) -> String {
    let raw = version.trim();
    if raw.is_empty() || raw.contains("..") || raw.contains('/') || raw.contains('\\') {
        return "latest".to_string();
    }
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .take(64)
        .collect();
    let trimmed = cleaned.trim_matches(|c| matches!(c, '.' | '-'));
    if trimmed.is_empty() || trimmed.contains("..") {
        "latest".to_string()
    } else {
        trimmed.to_string()
    }
}

pub(super) fn format_download_progress(
    downloaded: u64,
    total: Option<u64>,
    elapsed: Duration,
) -> String {
    let dl_mb = downloaded as f64 / (1024.0 * 1024.0);
    let secs = elapsed.as_secs_f64();
    let speed = if secs >= 0.15 && downloaded > 0 {
        let bps = downloaded as f64 / secs;
        if bps >= 1024.0 * 1024.0 {
            format!("{:.1} MB/s", bps / (1024.0 * 1024.0))
        } else {
            format!("{:.0} KB/s", (bps / 1024.0).max(1.0))
        }
    } else {
        "计算中".to_string()
    };
    match total {
        Some(t) if t > 0 => {
            let pct = ((downloaded.min(t) as f64 / t as f64) * 100.0).round() as u32;
            let total_mb = t as f64 / (1024.0 * 1024.0);
            format!("正在下载：{dl_mb:.2} / {total_mb:.2} MB（{pct}% · {speed}）")
        }
        _ => format!("正在下载：{dl_mb:.2} MB（{speed}）"),
    }
}

fn fetch_bytes(
    agent: &ureq::Agent,
    url: &str,
    max_bytes: usize,
    report_progress: bool,
) -> Result<Vec<u8>, FetchError> {
    if is_update_cancelled() {
        return Err(FetchError::Cancelled);
    }
    if report_progress {
        report_update_progress("正在连接下载服务器…");
    }
    let resp = agent
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| {
            if is_update_cancelled() {
                FetchError::Cancelled
            } else {
                FetchError::Message(e.to_string())
            }
        })?;
    if is_update_cancelled() {
        return Err(FetchError::Cancelled);
    }
    let total_len = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    let mut out = match total_len {
        Some(n) if (n as usize) <= max_bytes => Vec::with_capacity(n as usize),
        _ => Vec::new(),
    };
    let mut reader = resp.into_body().into_reader();
    let mut buf = [0u8; 32 * 1024];
    let started = Instant::now();
    let mut last_report = Instant::now()
        .checked_sub(PROGRESS_INTERVAL)
        .unwrap_or(started);
    if report_progress {
        report_update_progress(format_download_progress(0, total_len, Duration::ZERO));
    }
    loop {
        if is_update_cancelled() {
            return Err(FetchError::Cancelled);
        }
        let n = reader.read(&mut buf).map_err(|e| {
            if is_update_cancelled() {
                FetchError::Cancelled
            } else {
                FetchError::Message(format!("读取响应流失败：{e}"))
            }
        })?;
        if is_update_cancelled() {
            return Err(FetchError::Cancelled);
        }
        if n == 0 {
            break;
        }
        if out.len().saturating_add(n) > max_bytes {
            return Err(FetchError::Message(format!(
                "文件超出大小上限（{}）",
                format_size_limit(max_bytes)
            )));
        }
        out.extend_from_slice(&buf[..n]);
        if report_progress && last_report.elapsed() >= PROGRESS_INTERVAL {
            report_update_progress(format_download_progress(
                out.len() as u64,
                total_len,
                started.elapsed(),
            ));
            last_report = Instant::now();
        }
    }
    if report_progress && !is_update_cancelled() {
        report_update_progress(format_download_progress(
            out.len() as u64,
            total_len,
            started.elapsed(),
        ));
    }
    Ok(out)
}

/// 将已校验的新 `voocat.exe` 落盘并执行安全替换，随后拉起新版本实例。
pub(crate) fn install_and_relaunch(
    dirs: &AppDirs,
    instance_id: &str,
    version: &str,
    download_url: &str,
    sha256_url: Option<&str>,
    inline_sha256: Option<&str>,
) -> Result<InstallOutcome, String> {
    let exe_bytes = match download_and_verify_exe(download_url, sha256_url, inline_sha256) {
        Ok(bytes) => bytes,
        Err(FetchError::Cancelled) => return Ok(InstallOutcome::Cancelled),
        Err(FetchError::Message(msg)) => return Err(msg),
    };
    if is_update_cancelled() {
        return Ok(InstallOutcome::Cancelled);
    }
    let cur_exe = std::env::current_exe().map_err(|e| format!("无法定位当前程序路径：{e}"))?;

    if !cfg!(windows) {
        let safe_ver = sanitize_version_for_filename(version);
        let staged = dirs
            .home
            .join("updates")
            .join(format!("voocat-{safe_ver}.exe"));
        crate::settings::atomic_write(&staged, &exe_bytes)
            .map_err(|e| format!("保存暂存更新包失败：{e}"))?;
        return Ok(InstallOutcome::Installed {
            restart_requested: false,
        });
    }

    report_update_progress("校验通过，正在替换程序并重启…");
    let new_exe = new_exe_path(&cur_exe);
    let old_exe = old_exe_path(&cur_exe);
    let _ = fs::remove_file(&new_exe);
    if let Err(e) = fs::write(&new_exe, &exe_bytes) {
        let _ = fs::remove_file(&new_exe);
        return Err(format!("程序目录不可写（请检查权限）：{e}"));
    }
    if is_update_cancelled() {
        let _ = fs::remove_file(&new_exe);
        return Ok(InstallOutcome::Cancelled);
    }
    let _ = fs::remove_file(&old_exe);

    if let Err(e) = fs::rename(&cur_exe, &old_exe) {
        let _ = fs::remove_file(&new_exe);
        return Err(format!("无法重命名旧程序（可能被杀软锁定）：{e}"));
    }
    if let Err(e) = fs::rename(&new_exe, &cur_exe) {
        let _ = fs::rename(&old_exe, &cur_exe);
        let _ = fs::remove_file(&new_exe);
        return Err(format!("替换新版本失败，已自动回滚：{e}"));
    }

    spawn_updated_exe(&cur_exe, instance_id)?;
    Ok(InstallOutcome::Installed {
        restart_requested: true,
    })
}

#[cfg(any(windows, test))]
const WINDOWS_DELAYED_RELAUNCH_RAW_ARG: &str = r#"/C ping -n 3 127.0.0.1 >NUL & start "" "%VOOCAT_RELAUNCH_EXE%" run --id "%VOOCAT_RELAUNCH_ID%""#;

fn spawn_updated_exe(exe: &Path, instance_id: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;

        // 延迟约 2 秒再拉起新版，确保当前旧进程已退出并释放实例控制管道（兼容尚未带重试逻辑的旧版本目标包）。
        // 必须用 `raw_arg` 绕过 `Command::arg` 对双引号的 `\"` 转义，否则 `cmd.exe` 会把 `\"\"` 误判为 `\\` 文件名。
        let mut delayed = std::process::Command::new("cmd.exe");
        delayed
            .raw_arg(WINDOWS_DELAYED_RELAUNCH_RAW_ARG)
            .env("VOOCAT_RELAUNCH_EXE", exe)
            .env("VOOCAT_RELAUNCH_ID", instance_id)
            .env(RELAUNCH_ENV_FLAG, "1")
            .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
        if delayed.spawn().is_ok() {
            return Ok(());
        }

        let mut direct = std::process::Command::new(exe);
        direct
            .args(["run", "--id", instance_id])
            .env(RELAUNCH_ENV_FLAG, "1")
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        direct
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("新版本已替换，但自动重启失败，请手动重新打开 VooCat：{e}"))
    }
    #[cfg(not(windows))]
    {
        let mut cmd = std::process::Command::new(exe);
        cmd.args(["run", "--id", instance_id])
            .env(RELAUNCH_ENV_FLAG, "1");
        cmd.spawn()
            .map(|_| ())
            .map_err(|e| format!("新版本已替换，但自动重启失败，请手动重新打开 VooCat：{e}"))
    }
}

#[cfg(test)]
mod tests {
    use whisker_platform::settings::{request_update_cancel, reset_update_cancel};

    use super::{FetchError, WINDOWS_DELAYED_RELAUNCH_RAW_ARG, download_and_verify_exe};

    #[test]
    fn windows_relaunch_raw_arg_avoids_backslash_quote_escaping() {
        assert!(WINDOWS_DELAYED_RELAUNCH_RAW_ARG.starts_with("/C ping "));
        assert!(!WINDOWS_DELAYED_RELAUNCH_RAW_ARG.contains(r#"\""#));
        assert!(
            WINDOWS_DELAYED_RELAUNCH_RAW_ARG
                .contains(r#"start "" "%VOOCAT_RELAUNCH_EXE%" run --id "%VOOCAT_RELAUNCH_ID%""#)
        );
    }

    #[test]
    fn download_aborts_immediately_when_cancelled() {
        request_update_cancel();
        let res = download_and_verify_exe("https://example.invalid/voocat.zip", None, None);
        reset_update_cancel();
        assert_eq!(res, Err(FetchError::Cancelled));
    }
}
