//! 数据目录自动迁移的跨实例文件锁、过期锁清理与目录存在性辅助函数。

use std::{
    fs::{self, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime},
};

use whisker_core::paths::display_path;

pub(super) const MIGRATE_LOCK_FILE: &str = ".voocat-migrate.lock";
pub(super) const LOCK_STALE_AFTER: Duration = Duration::from_secs(30);
pub(super) const LOCK_WAIT_TIMEOUT: Duration = Duration::from_millis(2500);
const LOCK_POLL_INTERVAL: Duration = Duration::from_millis(50);

pub(super) struct MigrateLock(PathBuf);

enum LockTry {
    Acquired,
    Busy,
    StaleRemoved,
}

impl MigrateLock {
    pub(super) fn acquire(
        target: &Path,
        wait: Duration,
        stale: Duration,
    ) -> Result<Option<Self>, String> {
        let primary = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.join(MIGRATE_LOCK_FILE));
        let fallback = target.join(MIGRATE_LOCK_FILE);
        let lock_err =
            |p: &Path, e: io::Error| format!("创建迁移锁失败（{}）：{e}", display_path(p));
        let lock_path = match primary {
            Some(p) => match try_create_lock(&p, stale) {
                Ok(LockTry::Acquired) => return Ok(Some(Self(p))),
                Ok(LockTry::Busy | LockTry::StaleRemoved) => p,
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied && is_plain_dir(target) => {
                    fallback
                }
                Err(e) => return Err(lock_err(&p, e)),
            },
            None => fallback,
        };
        let deadline = Instant::now() + wait;
        let mut stale_retries = 0u8;
        loop {
            match try_create_lock(&lock_path, stale) {
                Ok(LockTry::Acquired) => return Ok(Some(Self(lock_path))),
                Ok(LockTry::StaleRemoved) if stale_retries < 2 => stale_retries += 1,
                Ok(LockTry::Busy | LockTry::StaleRemoved) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return Ok(None);
                    }
                    thread::sleep(LOCK_POLL_INTERVAL.min(deadline.saturating_duration_since(now)));
                }
                Err(e) => return Err(lock_err(&lock_path, e)),
            }
        }
    }
}

impl Drop for MigrateLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(super) fn is_plain_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir())
}

fn try_create_lock(path: &Path, stale_after: Duration) -> io::Result<LockTry> {
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut f) => {
            let _ = writeln!(f, "pid={}", std::process::id());
            Ok(LockTry::Acquired)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let stale = fs::symlink_metadata(path)
                .ok()
                .filter(|m| m.file_type().is_file())
                .and_then(|m| m.modified().ok())
                .and_then(|t| SystemTime::now().duration_since(t).ok())
                .is_some_and(|age| age > stale_after);
            if stale && fs::remove_file(path).is_ok() {
                Ok(LockTry::StaleRemoved)
            } else {
                Ok(LockTry::Busy)
            }
        }
        Err(e) => Err(e),
    }
}
