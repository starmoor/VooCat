//! 平台抽象：内核、运行时与 OS 之间的契约。只放 trait 和纯数据类型，任何平台都能 headless 实现。
//! 子模块导航：生物共振调试契约 `bio_debug`、平台能力探测 `capabilities`、猫咪属性面板视图 `cat_attributes`、快捷聊天历史状态机 `chat_history`、原生数值调试快照 `debug`、控制管道分帧 `framing`、无头平台实现 `headless`、运行信息 `info`、首启引导契约 `onboard`、猫咪档案卡片 `pet_profile`、平台主 trait `platform`、设置面板契约 `settings`、音效契约 `sound`、桌面便签契约 `sticky_notes`、离屏表面 `surface`。

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

pub mod bio_debug;
pub mod capabilities;
pub mod cat_attributes;
pub mod debug;
pub mod framing;
pub mod headless;
pub mod info;
pub mod onboard;
pub mod pet_profile;
pub mod platform;
pub mod settings;
pub mod sound;
pub mod sticky_notes;
pub mod surface;

pub use capabilities::{BackdropTier, DpiTier, OsFamily, PlatformCapabilities};

/// 快捷聊天输入栏的纯内存历史翻阅状态机（供各平台原生输入弹窗复用并离线单测）。
pub mod chat_history {
    /// 内存中最多保留的已发送历史条数。
    pub const MAX_HISTORY: usize = 32;

    /// 快捷聊天输入历史与未发送草稿暂存状态机。
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct ChatHistory {
        entries: Vec<String>,
        cursor: Option<usize>,
        draft: String,
    }

    impl ChatHistory {
        /// 记录一条已发送消息：去首尾空白、忽略空串、相邻去重、超出上限淘汰最旧并重置游标。
        pub fn push(&mut self, text: &str) {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return;
            }
            if self.entries.last().map(String::as_str) != Some(trimmed) {
                self.entries.push(trimmed.to_string());
                if self.entries.len() > MAX_HISTORY {
                    let excess = self.entries.len() - MAX_HISTORY;
                    self.entries.drain(0..excess);
                }
            }
            self.reset_cursor();
        }

        /// 按上键向前翻一条历史；首次进入翻阅时暂存当前未发送草稿，已在最旧一条时返回 `None`。
        pub fn step_older(&mut self, current_input: &str) -> Option<String> {
            if self.entries.is_empty() {
                return None;
            }
            let next_idx = match self.cursor {
                None => {
                    self.draft = current_input.to_string();
                    self.entries.len() - 1
                }
                Some(0) => return None,
                Some(i) => i - 1,
            };
            self.cursor = Some(next_idx);
            self.entries.get(next_idx).cloned()
        }

        /// 按下键向后翻一条历史；越过最新一条时退出翻阅并恢复暂存草稿，未在翻阅时返回 `None`。
        pub fn step_newer(&mut self) -> Option<String> {
            let idx = self.cursor?;
            if idx + 1 < self.entries.len() {
                let next_idx = idx + 1;
                self.cursor = Some(next_idx);
                self.entries.get(next_idx).cloned()
            } else {
                self.cursor = None;
                Some(std::mem::take(&mut self.draft))
            }
        }

        /// 重置翻阅游标与暂存草稿（保留已发送的历史列表）。
        pub fn reset_cursor(&mut self) {
            self.cursor = None;
            self.draft.clear();
        }

        /// 返回当前保存的历史条数。
        pub fn len(&self) -> usize {
            self.entries.len()
        }

        /// 当前是否尚无历史记录。
        pub fn is_empty(&self) -> bool {
            self.entries.is_empty()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn deduplicates_consecutive_and_caps_at_max_history() {
            let mut h = ChatHistory::default();
            h.push("   ");
            assert!(h.is_empty());
            h.push("早安");
            h.push("  早安  ");
            assert_eq!(h.len(), 1);
            h.push("午安");
            h.push("早安");
            assert_eq!(h.len(), 3);

            for i in 0..(MAX_HISTORY + 10) {
                h.push(&format!("msg-{i}"));
            }
            assert_eq!(h.len(), MAX_HISTORY);
            assert_eq!(h.step_older(""), Some(format!("msg-{}", MAX_HISTORY + 9)));
        }

        #[test]
        fn navigates_up_down_and_restores_unsent_draft() {
            let mut h = ChatHistory::default();
            assert_eq!(h.step_older("还没发"), None);
            assert_eq!(h.step_newer(), None);

            h.push("第一句");
            h.push("第二句");
            h.push("第三句");

            // 首次按上键暂存草稿，并依次向前翻到最旧一条。
            assert_eq!(h.step_older("正在打字…"), Some("第三句".into()));
            assert_eq!(h.step_older("第三句"), Some("第二句".into()));
            assert_eq!(h.step_older("第二句"), Some("第一句".into()));
            // 已在最旧一条时再按上键保持不变。
            assert_eq!(h.step_older("第一句"), None);

            // 按下键向后翻，越过最新一条时恢复草稿。
            assert_eq!(h.step_newer(), Some("第二句".into()));
            assert_eq!(h.step_newer(), Some("第三句".into()));
            assert_eq!(h.step_newer(), Some("正在打字…".into()));
            // 已回到草稿后继续按下键无操作。
            assert_eq!(h.step_newer(), None);
        }

        #[test]
        fn reset_cursor_preserves_entries_and_clears_draft() {
            let mut h = ChatHistory::default();
            h.push("测试一句");
            assert_eq!(h.step_older("草稿"), Some("测试一句".into()));
            h.reset_cursor();
            assert_eq!(h.step_newer(), None);
            assert_eq!(h.step_older("新草稿"), Some("测试一句".into()));
            assert_eq!(h.step_newer(), Some("新草稿".into()));
        }
    }
}
