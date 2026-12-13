//! 提醒表与 `voocat mod import` 共用的跨进程文件锁及过期锁清理。

use std::{
    io::{self, Write as _},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// 等锁的上限。持锁的一圈只是读写一个小文件，正常几毫秒。
pub(crate) const LOCK_WAIT: Duration = Duration::from_secs(3);
/// 锁文件放了这么久还在，算拿着它的进程死掉了。
pub(crate) const LOCK_STALE_AFTER: Duration = Duration::from_secs(30);
const LOCK_POLL: Duration = Duration::from_millis(20);

/// 提醒表的跨进程锁：同目录下的 `reminders.lock`，原子地建得出文件就是拿到了。
#[derive(Debug)]
pub(crate) struct Lock(PathBuf);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// 拿锁，最多等 `wait`。拿锁的进程死掉会留下文件，所以文件放了太久就当成死的清掉。
pub(crate) fn acquire_lock(path: &Path, wait: Duration) -> io::Result<Lock> {
    let lock_path = path.with_extension("lock");
    let deadline = Instant::now() + wait;
    loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut file) => {
                // 留一行是谁、什么时候拿的，锁出问题时给人看。
                let stamp = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                // 没写成就把锁放掉再报，不然留下一个锁文件拦住后面的人。
                if let Err(e) = writeln!(file, "{} {stamp}", std::process::id()) {
                    drop(file);
                    let _ = std::fs::remove_file(&lock_path);
                    return Err(e);
                }
                return Ok(Lock(lock_path));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => break_if_stale(&lock_path),
            Err(e) => return Err(e),
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                format!(
                    "{} 被别的进程占着，等了 {} 毫秒没放",
                    lock_path.display(),
                    wait.as_millis()
                ),
            ));
        }
        thread::sleep(LOCK_POLL);
    }
}

/// 锁文件太老就清掉。改名是原子的：几个等待者同时判定过期，只有一个改得动，
/// 其余的发现文件没了，回去重试时要么拿到锁，要么撞上新持有者。
/// 改完再对一下文件的修改时刻，改走的若不是刚才看到的那个旧锁，说明中间有人刚拿到，原样放回去。
fn break_if_stale(lock_path: &Path) {
    let Ok(modified) = std::fs::metadata(lock_path).and_then(|meta| meta.modified()) else {
        return;
    };
    // 修改时刻在未来（系统时间被往回调过）不算老。
    let Ok(age) = modified.elapsed() else {
        return;
    };
    if age < LOCK_STALE_AFTER {
        return;
    }
    let junk = lock_path.with_extension(format!(
        "lock.old-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    if std::fs::rename(lock_path, &junk).is_err() {
        return;
    }
    let still_the_old_one = std::fs::metadata(&junk)
        .and_then(|meta| meta.modified())
        .is_ok_and(|seen| seen == modified);
    if still_the_old_one {
        let _ = std::fs::remove_file(&junk);
    } else {
        let _ = std::fs::rename(&junk, lock_path);
    }
}
