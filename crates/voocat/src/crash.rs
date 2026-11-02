//! 崩溃报告与启动自检清理：捕获未处理 panic 写脱敏报告，启动时清理过期日志、崩溃记录与孤儿临时文件。

use std::{
    cell::Cell,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Write},
    panic::AssertUnwindSafe,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use whisker_core::paths::{AppDirs, display_path};

/// 日志与崩溃报告保留天数。
pub const LOG_MAX_AGE: Duration = Duration::from_secs(30 * 86_400);
/// 原子写盘遗留的临时文件宽限时长。
pub const TMP_MAX_AGE: Duration = Duration::from_secs(3_600);
/// 单个崩溃报告里 panic 正文最大字符数，防异常大对象写爆磁盘。
const MAX_PAYLOAD_CHARS: usize = 2048;

static CRASH_SEQ: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static IN_PANIC_HOOK: Cell<bool> = const { Cell::new(false) };
}

struct ReentrancyGuard;
impl Drop for ReentrancyGuard {
    fn drop(&mut self) {
        let _ = IN_PANIC_HOOK.try_with(|flag| flag.set(false));
    }
}

/// 启动清理统计。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CleanupReport {
    pub removed_logs: usize,
    pub removed_crashes: usize,
    pub removed_temps: usize,
}

impl CleanupReport {
    pub fn total(&self) -> usize {
        self.removed_logs + self.removed_crashes + self.removed_temps
    }
}

/// 安装进程级 panic 钩子：把脱敏后的崩溃摘要写入 `<logs_dir>/crash-<unix_ms>-<pid>-<seq>.log`，
/// 同时保留原有 stderr 输出。绝不转储环境变量或配置密钥，按线程防重入且隔离钩子内异常。
pub fn install_panic_hook(logs_dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let entered = IN_PANIC_HOOK
            .try_with(|flag| {
                if flag.get() {
                    false
                } else {
                    flag.set(true);
                    true
                }
            })
            .unwrap_or(false);
        if entered {
            let _guard = ReentrancyGuard;
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
                let now_ms = unix_ms_now();
                let pid = std::process::id();
                let thread_name = std::thread::current()
                    .name()
                    .unwrap_or("unnamed")
                    .to_string();
                let location = info
                    .location()
                    .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()));
                let payload = extract_payload(info);
                let report = format_crash_report(
                    crate::cli::VERSION,
                    now_ms,
                    pid,
                    &thread_name,
                    location.as_deref(),
                    &payload,
                );
                let _ = write_crash_file(&logs_dir, now_ms, pid, &report);
            }));
        }
        previous(info);
    }));
}

pub(crate) fn unix_ms_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn extract_payload(info: &std::panic::PanicHookInfo<'_>) -> String {
    let raw = if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    };
    sanitize_payload(&raw, MAX_PAYLOAD_CHARS)
}

/// 转义控制字符防止日志注入，遮蔽常见密钥前缀，并按字符数截断。
pub fn sanitize_payload(s: &str, limit: usize) -> String {
    let redacted = redact_secrets(s);
    let mut out = String::new();
    for (i, ch) in redacted.chars().enumerate() {
        if i >= limit {
            out.push_str("...(truncated)");
            break;
        }
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn mask_url_userinfo(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cur = 0;
    while let Some(rel) = input[cur..].find("://") {
        let body = cur + rel + 3;
        out.push_str(&input[cur..body]);
        let mut at = None;
        for (off, ch) in input[body..].char_indices() {
            if ch == '@' {
                at = Some(body + off);
                continue;
            }
            if ch.is_whitespace()
                || matches!(
                    ch,
                    '/' | '?' | '#' | '"' | '\'' | ')' | ',' | ';' | '<' | '>'
                )
            {
                break;
            }
        }
        if let Some(at_idx) = at
            && at_idx > body
        {
            out.push_str("***");
            cur = at_idx;
        } else {
            cur = body;
        }
    }
    out.push_str(&input[cur..]);
    out
}

fn zhipu_key_len(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let left = bytes.iter().take_while(|b| b.is_ascii_hexdigit()).count();
    if left < 20 || bytes.get(left) != Some(&b'.') {
        return None;
    }
    let right = bytes[left + 1..]
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        .count();
    (right >= 8).then_some(left + 1 + right)
}

fn redact_secrets(input: &str) -> String {
    let masked = mask_url_userinfo(input);
    let mut out = String::with_capacity(masked.len());
    let mut rest = masked.as_str();
    let mut prev_boundary = true;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("sk-") {
            let take = after
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
                .count();
            if take >= 8 {
                out.push_str("sk-***");
                rest = &after[take..];
                prev_boundary = false;
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix("Bearer ") {
            let take = after
                .bytes()
                .take_while(|b| !b.is_ascii_whitespace() && *b != b'"' && *b != b'\'')
                .count();
            if take >= 8 {
                out.push_str("Bearer ***");
                rest = &after[take..];
                prev_boundary = false;
                continue;
            }
        }
        if prev_boundary
            && rest.as_bytes()[0].is_ascii_hexdigit()
            && let Some(len) = zhipu_key_len(rest)
        {
            out.push_str("***");
            rest = &rest[len..];
            prev_boundary = false;
            continue;
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        out.push(ch);
        prev_boundary = !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
        rest = &rest[ch.len_utf8()..];
    }
    out
}

/// 生成纯文本脱敏崩溃摘要，仅包含版本、时间、进程号、线程名、源码位置与脱敏后的 panic 消息。
pub fn format_crash_report(
    version: &str,
    unix_ms: u64,
    pid: u32,
    thread_name: &str,
    location: Option<&str>,
    payload: &str,
) -> String {
    let loc = location.unwrap_or("unknown");
    format!(
        "voocat crash report\nversion: {version}\nunix_ms: {unix_ms}\npid: {pid}\nthread: {thread_name}\nlocation: {loc}\nmessage: {payload}\n"
    )
}

fn write_crash_file(logs_dir: &Path, unix_ms: u64, pid: u32, body: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(logs_dir)?;
    for _ in 0..8 {
        let seq = CRASH_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = logs_dir.join(format!("crash-{unix_ms}-{pid}-{seq}.log"));
        let mut opts = OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&path) {
            Ok(mut file) => {
                file.write_all(body.as_bytes())?;
                let _ = file.sync_all();
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "crash log filename collision",
    ))
}

/// 把损坏的配置文件改名成 `<原名>.broken.<时间戳>` 留证，避免覆盖历史备份，返回可直接写进日志的说明。
pub fn quarantine_broken(path: &Path) -> String {
    let stamp = unix_ms_now();
    for suffix in 0..8u32 {
        let mut os = OsString::from(path.as_os_str());
        if suffix == 0 {
            os.push(format!(".broken.{stamp}"));
        } else {
            os.push(format!(".broken.{stamp}-{suffix}"));
        }
        let broken = PathBuf::from(os);
        if broken.exists() {
            continue;
        }
        match fs::rename(path, &broken) {
            Ok(()) => return format!("已改名成 {}", display_path(&broken)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return format!("想改名成 {} 但没改成：{err}", display_path(&broken)),
        }
    }
    format!("想隔离 {} 但目标名冲突", display_path(path))
}

/// 启动时清理过期日志、过期崩溃报告与超期原子写盘临时文件。
/// 应在打开当日日志文件之前调用；严格跳过符号链接目录与符号链接文件，单个删除失败不阻断启动。
pub fn cleanup_stale_files(dirs: &AppDirs, instance_id: &str, now: SystemTime) -> CleanupReport {
    let mut report = CleanupReport::default();

    // 1. 全局崩溃目录：仅清 crash-*.log
    let global_logs = dirs.home.join("logs");
    report.removed_crashes += prune_dir(&global_logs, now, LOG_MAX_AGE, is_crash_log);

    // 2. 实例日志目录：清过期日常日志（YYYY-MM-DD.log）与崩溃日志
    let inst_logs = dirs.instance_logs_dir(instance_id);
    report.removed_crashes += prune_dir(&inst_logs, now, LOG_MAX_AGE, is_crash_log);
    report.removed_logs += prune_dir(&inst_logs, now, LOG_MAX_AGE, is_daily_log);

    // 3. 配置目录与实例目录：清超过 1 小时的原子写盘孤儿临时文件 (*.tmp-<pid>-<seq>)
    report.removed_temps += prune_dir(&dirs.config_dir(), now, TMP_MAX_AGE, is_atomic_tmp);
    report.removed_temps += prune_dir(
        &dirs.instance_dir(instance_id),
        now,
        TMP_MAX_AGE,
        is_atomic_tmp,
    );

    report
}

fn is_crash_log(name: &str) -> bool {
    name.starts_with("crash-") && name.ends_with(".log")
}

/// 只匹配 `YYYY-MM-DD.log`，避免误删用户手放的其他 `.log` 文件。
fn is_daily_log(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 14
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
        && &b[10..14] == b".log"
}

/// 只匹配原子写盘产生的 `<name>.tmp-<pid>-<seq>`（尾段仅含数字与连字符）。
fn is_atomic_tmp(name: &str) -> bool {
    let Some((_, tail)) = name.rsplit_once(".tmp-") else {
        return false;
    };
    !tail.is_empty()
        && tail.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        && tail.bytes().any(|b| b.is_ascii_digit())
}

fn prune_dir(dir: &Path, now: SystemTime, max_age: Duration, matcher: fn(&str) -> bool) -> usize {
    // 目录本身如果是符号链接，直接跳过，避免穿透删除外部目录。
    let Ok(dir_meta) = fs::symlink_metadata(dir) else {
        return 0;
    };
    if !dir_meta.file_type().is_dir() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !matcher(name_str) {
            continue;
        }
        let path = entry.path();
        // 用 symlink_metadata 避免跟随符号链接误删目标文件。
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        let Ok(age) = now.duration_since(modified) else {
            continue;
        };
        if age >= max_age && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dirs(tag: &str) -> AppDirs {
        let dir = std::env::temp_dir().join(format!("voocat-crash-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let dirs = AppDirs { home: dir };
        dirs.ensure().unwrap();
        dirs
    }

    #[test]
    fn sanitize_payload_escapes_newlines_redacts_secrets_and_truncates() {
        let long = "x".repeat(MAX_PAYLOAD_CHARS + 50);
        let truncated = sanitize_payload(&long, MAX_PAYLOAD_CHARS);
        assert!(truncated.ends_with("...(truncated)"));
        assert!(truncated.chars().count() < long.chars().count());

        let dirty = "err\nfake: header\rkey=sk-1234567890abcdef auth=Bearer secretToken123";
        let clean = sanitize_payload(dirty, MAX_PAYLOAD_CHARS);
        assert!(!clean.contains('\n') && !clean.contains('\r'));
        assert!(clean.contains("sk-***"));
        assert!(!clean.contains("1234567890abcdef"));
        assert!(clean.contains("Bearer ***"));
        assert!(!clean.contains("secretToken123"));

        let body = format_crash_report(
            "0.1.0",
            1_700_000_000_000,
            42,
            "main",
            Some("src/main.rs:10:5"),
            "boom",
        );
        assert!(body.contains("version: 0.1.0"));
        assert!(body.contains("pid: 42"));
        assert!(body.contains("thread: main"));
        assert!(body.contains("location: src/main.rs:10:5"));
        assert!(body.contains("message: boom"));
    }

    #[test]
    fn write_crash_file_avoids_same_ms_collision() {
        let dirs = temp_dirs("write");
        let logs = dirs.home.join("logs");
        let p1 = write_crash_file(&logs, 12345, 99, "report 1").unwrap();
        let p2 = write_crash_file(&logs, 12345, 99, "report 2").unwrap();
        assert_ne!(p1, p2);
        assert_eq!(fs::read_to_string(&p1).unwrap(), "report 1");
        assert_eq!(fs::read_to_string(&p2).unwrap(), "report 2");
        let _ = fs::remove_dir_all(&dirs.home);
    }

    #[test]
    fn quarantine_broken_keeps_multiple_backups() {
        let dirs = temp_dirs("quarantine");
        let cfg = dirs.config_dir().join("settings.toml");
        fs::write(&cfg, "bad 1").unwrap();
        let msg1 = quarantine_broken(&cfg);
        assert!(msg1.contains("settings.toml.broken."), "{msg1}");
        assert!(!cfg.exists());

        fs::write(&cfg, "bad 2").unwrap();
        let msg2 = quarantine_broken(&cfg);
        assert!(msg2.contains("settings.toml.broken."), "{msg2}");
        assert_ne!(msg1, msg2);
        let _ = fs::remove_dir_all(&dirs.home);
    }

    #[test]
    fn cleanup_stale_files_prunes_only_matching_old_files() {
        let dirs = temp_dirs("cleanup");
        let global_logs = dirs.home.join("logs");
        let inst_logs = dirs.instance_logs_dir("cat-1");
        fs::create_dir_all(&global_logs).unwrap();
        fs::create_dir_all(&inst_logs).unwrap();

        let old_crash = global_logs.join("crash-1-1-0.log");
        let old_daily = inst_logs.join("2025-01-01.log");
        let custom_log = inst_logs.join("custom-notes.log");
        let old_tmp = dirs.config_dir().join("settings.tmp-1-0");
        let user_tmp_like = dirs.config_dir().join("notes.tmp-backup.toml");
        let keep_cfg = dirs.config_dir().join("settings.toml");
        fs::write(&old_crash, "old").unwrap();
        fs::write(&old_daily, "old").unwrap();
        fs::write(&custom_log, "keep").unwrap();
        fs::write(&old_tmp, "tmp").unwrap();
        fs::write(&user_tmp_like, "keep").unwrap();
        fs::write(&keep_cfg, "volume = 80\n").unwrap();

        // 模拟 31 天后的“现在”，仅过期匹配文件被清理，自定义日志和类似命名文件保留。
        let future = SystemTime::now() + Duration::from_secs(31 * 86_400);
        let report = cleanup_stale_files(&dirs, "cat-1", future);
        assert_eq!(report.removed_crashes, 1);
        assert_eq!(report.removed_logs, 1);
        assert_eq!(report.removed_temps, 1);
        assert!(!old_crash.exists());
        assert!(!old_daily.exists());
        assert!(!old_tmp.exists());
        assert!(custom_log.exists());
        assert!(user_tmp_like.exists());
        assert!(keep_cfg.exists());

        // 刚写的新文件在当前时刻不会被误删。
        let fresh_crash = global_logs.join("crash-2-1-0.log");
        let fresh_tmp = dirs.config_dir().join("llm.tmp-1-1");
        fs::write(&fresh_crash, "new").unwrap();
        fs::write(&fresh_tmp, "new").unwrap();
        let report_now = cleanup_stale_files(&dirs, "cat-1", SystemTime::now());
        assert_eq!(report_now.total(), 0);
        assert!(fresh_crash.exists());
        assert!(fresh_tmp.exists());

        let _ = fs::remove_dir_all(&dirs.home);
    }

    #[test]
    fn redact_secrets_masks_userinfo_and_zhipu_keys() {
        let scheme = "https";
        let zhipu = "0123456789abcdef0123.AbCd_EfG-9";
        let raw = format!("{scheme}://alice:s3cr3t@api.example.com/v1 err key={zhipu} ok=1");
        let got = sanitize_payload(&raw, 400);
        assert!(!got.contains("alice"), "{got}");
        assert!(!got.contains("s3cr3t"), "{got}");
        assert!(!got.contains(zhipu), "{got}");
        assert!(got.contains("***@api.example.com/v1"), "{got}");
        assert!(got.contains("key=***"), "{got}");
        assert!(got.contains("ok=1"), "{got}");
    }
}
