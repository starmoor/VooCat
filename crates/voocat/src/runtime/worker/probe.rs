//! 后台开箱网络探测分离通道：将耗时的 LLM 探活与模型列表拉取独立于本地提醒写盘队列运行，避免阻塞退出收尾。

use std::{sync::mpsc::Sender, thread, time::Duration};

use super::SideDone;

/// 在独立短生命周期分离线程上执行一次探测任务，结果经 `done_tx` 回传主循环。
pub(super) fn spawn_probe_task<F>(done_tx: Sender<SideDone>, name: &str, task: F) -> bool
where
    F: FnOnce() -> SideDone + Send + 'static,
{
    thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let done = task();
            let _ = done_tx.send(done);
        })
        .is_ok()
}

/// 发起一次独立的开箱第四幕 LLM 探活（15 秒超时），不占用本地写盘队列。
pub(super) fn spawn_ping_llm(
    done_tx: Sender<SideDone>,
    req_id: u64,
    provider: whisker_llm::Provider,
) -> bool {
    spawn_probe_task(done_tx, "voocat-probe-ping", move || SideDone::LlmPinged {
        req_id,
        result: ping_llm(&provider),
    })
}

/// 发起一次独立的开箱第四幕模型列表拉取（12 秒超时），不占用本地写盘队列。
pub(super) fn spawn_list_models(
    done_tx: Sender<SideDone>,
    req_id: u64,
    provider: whisker_llm::Provider,
) -> bool {
    spawn_probe_task(done_tx, "voocat-probe-models", move || {
        SideDone::ModelsListed {
            req_id,
            result: crate::llm_config::fetch_models(&provider),
        }
    })
}

fn ping_llm(provider: &whisker_llm::Provider) -> Result<(), whisker_llm::client::LlmError> {
    let client = whisker_llm::Client::new(Duration::from_secs(15))?;
    client.ping(provider)?;
    Ok(())
}
