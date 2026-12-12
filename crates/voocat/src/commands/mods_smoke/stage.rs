//! 离线冒烟测试的临时隔离目录复制（含文件数/体积上限）与脱敏模拟快照。

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Value as Json, json};

const MAX_STAGE_FILES: usize = 512;
const MAX_STAGE_BYTES: u64 = 8 * 1024 * 1024;

pub(super) static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

pub(super) struct TempStage {
    pub(super) root: PathBuf,
}

impl Drop for TempStage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub(super) fn mock_state() -> Json {
    json!({
        "presence": "active",
        "behavior": "发呆",
        "behavior_key": "idle",
        "local_time": "14:30",
        "day_phase": "afternoon",
        "needs": {
            "hunger": 30.0,
            "thirst": 25.0,
            "fatigue": 20.0,
            "weight": 40.0,
            "happiness": 80.0,
        },
        "affect": {
            "joy": 0.6,
            "fear": 0.0,
            "anger": 0.0,
        },
        "profile": {
            "breed": "orange_tabby",
            "age_months": 18.0,
            "effective_lively": 65.0,
        },
        "surface": "ground",
        "do_not_disturb": false,
        "pomodoro": {
            "phase": "focus",
            "paused": false,
            "quiet_focus": false,
        },
        "mood": "calm",
        "focus": {
            "app": "editor",
            "category": "coding",
        },
        "work_minutes": 45,
    })
}

pub(super) fn stage_mod_dir(src: &Path, mod_id: &str) -> Result<TempStage, String> {
    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let root = std::env::temp_dir().join(format!(
        "voocat-mod-smoke-{}-{seq}-{nanos}",
        std::process::id()
    ));
    let dst = root.join(mod_id);
    fs::create_dir_all(&dst).map_err(|e| format!("创建冒烟临时目录失败：{e}"))?;
    let stage = TempStage { root };
    let mut files = 0usize;
    let mut bytes = 0u64;
    copy_dir_bounded(src, &dst, &mut files, &mut bytes)?;
    Ok(stage)
}

fn copy_dir_bounded(
    src: &Path,
    dst: &Path,
    files: &mut usize,
    bytes: &mut u64,
) -> Result<(), String> {
    let entries = fs::read_dir(src).map_err(|e| format!("读取 {} 失败：{e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("遍历 {} 失败：{e}", src.display()))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("读取 {} 元数据失败：{e}", path.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let target = dst.join(entry.file_name());
        if meta.file_type().is_dir() {
            fs::create_dir_all(&target)
                .map_err(|e| format!("创建 {} 失败：{e}", target.display()))?;
            copy_dir_bounded(&path, &target, files, bytes)?;
        } else if meta.file_type().is_file() {
            *files += 1;
            if *files > MAX_STAGE_FILES {
                return Err(format!("mod 文件数超过冒烟隔离上限 {MAX_STAGE_FILES}"));
            }
            *bytes = bytes.saturating_add(meta.len());
            if *bytes > MAX_STAGE_BYTES {
                return Err("mod 总大小超过冒烟隔离上限 8 MiB".into());
            }
            fs::copy(&path, &target).map_err(|e| format!("复制 {} 失败：{e}", path.display()))?;
        }
    }
    Ok(())
}
