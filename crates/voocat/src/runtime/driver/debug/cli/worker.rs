//! 调试 CLI 快捷命令后台线程队列、并发去重守卫与已完成结果回收。

use std::{
    collections::HashSet,
    sync::{Mutex, OnceLock},
    thread,
};

use super::{App, push_output_lines};

struct CliDone {
    app_id: String,
    label: String,
    ok: bool,
    output: String,
}

static PENDING: OnceLock<Mutex<Vec<CliDone>>> = OnceLock::new();
static IN_FLIGHT: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();

fn pending_queue() -> &'static Mutex<Vec<CliDone>> {
    PENDING.get_or_init(|| Mutex::new(Vec::new()))
}

fn in_flight_set() -> &'static Mutex<HashSet<(String, String)>> {
    IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

struct FlightGuard {
    key: (String, String),
}

impl Drop for FlightGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = in_flight_set().lock() {
            set.remove(&self.key);
        }
    }
}

pub(super) fn spawn_async<F>(app: &mut App, label: &'static str, runner: F)
where
    F: FnOnce() -> Result<String, String> + Send + 'static,
{
    let key = (app.id.clone(), label.to_string());
    let inserted = in_flight_set()
        .lock()
        .map(|mut set| set.insert(key.clone()))
        .unwrap_or(false);
    if !inserted {
        app.set_debug_feedback_tagged("cli", format!("{label} 正在后台执行，请稍候"));
        return;
    }
    app.set_debug_feedback_tagged("cli", format!("已在后台运行：{label}…"));
    let app_id = app.id.clone();
    let label_str = label.to_string();
    let spawned = thread::Builder::new()
        .name(format!("voocat-cli-{label}"))
        .spawn(move || {
            let _guard = FlightGuard { key };
            let (ok, output) = match runner() {
                Ok(text) => (true, text),
                Err(err) => (false, err),
            };
            if let Ok(mut q) = pending_queue().lock() {
                q.push(CliDone {
                    app_id,
                    label: label_str,
                    ok,
                    output,
                });
            }
        });
    if let Err(e) = spawned {
        if let Ok(mut set) = in_flight_set().lock() {
            set.remove(&(app.id.clone(), label.to_string()));
        }
        push_output_lines(app, label, false, &format!("创建后台线程失败：{e}"));
    }
}

/// 取走属于当前 `app.id` 的已完成异步 CLI 结果并写入调试日志与反馈条，返回是否有新结果。
pub(in crate::runtime::driver::debug) fn drain_results(app: &mut App) -> bool {
    let ready: Vec<CliDone> = match pending_queue().lock() {
        Ok(mut q) => {
            let mut mine = Vec::new();
            let mut i = 0;
            while i < q.len() {
                if q[i].app_id == app.id {
                    mine.push(q.remove(i));
                } else {
                    i += 1;
                }
            }
            mine
        }
        Err(_) => Vec::new(),
    };
    if ready.is_empty() {
        return false;
    }
    for done in ready {
        push_output_lines(app, &done.label, done.ok, &done.output);
    }
    true
}
