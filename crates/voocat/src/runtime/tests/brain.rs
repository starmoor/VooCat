//! 运行时里大模型这条线的测试：回话接上规则版的话、工具名单、请求失败时的表现、mod 改写的话怎么接上来。
//! 子模块导航：回话衔接与记忆测试 `replies`、工具调用与控制通道测试 `tools_and_control`。

use whisker_core::mind::{Back, Reason};
use whisker_llm::ChatOutcome;

use super::*;
use crate::runtime::brain::Ask;

/// 临时目录，名字带进程号与序号：并行跑与上次残留都不会撞。
pub(super) fn scratch(tag: &str) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "voocat-brain-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// 等后台线程把提醒表写到 `count` 条，最多五秒。
fn wait_for_entries(path: &std::path::Path, count: usize) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let have = crate::reminders::load(path)
            .map(|entries| entries.len())
            .unwrap_or(0);
        if have >= count {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "后台线程没把提醒写进去"
        );
        thread::sleep(std::time::Duration::from_millis(5));
    }
}

pub(super) fn outcome(content: &str, tools: Vec<whisker_llm::ToolCall>) -> ChatOutcome {
    ChatOutcome {
        content: content.into(),
        tool_calls: tools,
        ..ChatOutcome::default()
    }
}

pub(super) fn react() -> Ask {
    Ask::React {
        reason: Reason::Returned {
            minutes: 95,
            back: Back::Long,
        },
        fallback: "回来啦！午饭吃了什么好吃的？".into(),
        ms: 5000,
    }
}

/// 走一遍内核：规则版的话先说出来。
fn say_rule_line(app: &mut App) {
    app.world
        .say("回来啦！午饭吃了什么好吃的？", app.clock.mono(), 5000);
}

/// 临时目录，开头先把残留清掉：上次跑到一半被打断留下的文件会让条数对不上。
fn scratch_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("voocat-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

mod replies;
mod tools_and_control;
