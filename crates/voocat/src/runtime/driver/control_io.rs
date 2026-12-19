//! 控制通道与卡顿恢复：控制请求日志脱敏、排队请求处理与主循环卡顿后重装低级键鼠钩子。

use std::sync::mpsc::Receiver;

use super::super::{App, ControlRequest, brain, control};

const REQUEST_BRIEF_CHARS: usize = 120;

/// 控制请求进日志前脱敏并截断，遮蔽 `sim-call` 的 `key` 字段及常见凭据。
fn redact_control_line(brain: Option<&brain::Brain>, line: &str) -> String {
    let masked = match serde_json::from_str::<serde_json::Value>(line) {
        Ok(mut v)
            if v.get("cmd").and_then(serde_json::Value::as_str) == Some("sim-call")
                && v.get("key").is_some() =>
        {
            v["key"] = serde_json::Value::String("<redacted>".into());
            v.to_string()
        }
        _ => line.to_string(),
    };
    brain::sanitize_log(brain, &masked, REQUEST_BRIEF_CHARS)
}

impl App {
    pub(in crate::runtime) fn answer_control(&mut self, control_rx: &Receiver<ControlRequest>) {
        while let Ok(request) = control_rx.try_recv() {
            if request
                .state
                .compare_exchange(
                    crate::runtime::REQ_PENDING,
                    crate::runtime::REQ_CLAIMED,
                    std::sync::atomic::Ordering::AcqRel,
                    std::sync::atomic::Ordering::Acquire,
                )
                .is_err()
            {
                let brief = redact_control_line(self.brain.as_ref(), &request.line);
                self.logger
                    .warn("control", &format!("控制请求已超时放弃，跳过执行：{brief}"));
                continue;
            }
            let reply = match control::parse(&request.line) {
                Ok(control) => control::handle(self, control),
                Err(message) => control::error(&message),
            };
            if request.reply.send(reply.to_string()).is_err() {
                let brief = redact_control_line(self.brain.as_ref(), &request.line);
                self.logger.warn(
                    "control",
                    &format!("控制请求办完了但没人收回复，命令行那边已经按超时回去：{brief}"),
                );
            }
        }
    }

    /// 主循环单轮卡顿超时后重装低级键鼠钩子（扣除模态弹窗阻塞耗时）。
    pub(in crate::runtime) fn rearm_after_stall(&mut self, turn: std::time::Duration) {
        let busy = turn.saturating_sub(self.modal_time);
        if busy < crate::runtime::STALL_WARN {
            return;
        }
        self.logger.warn(
            "run",
            &format!("主循环这一轮卡了 {} 毫秒", busy.as_millis()),
        );
        if let Some(s) = self.surface.as_mut()
            && let Err(e) = s.rearm_sensors()
        {
            self.logger
                .warn("run", &format!("钩子重装失败，猫可能收不到键鼠：{e}"));
        }
    }
}
