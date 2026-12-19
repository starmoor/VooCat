//! 运行时首次开箱第四幕大模型列表异步拉取、序号去重与重置逻辑。

use super::App;

impl App {
    pub(super) fn bump_onboard_models_seq(&mut self) {
        self.onboard_models.seq = self.onboard_models.seq.wrapping_add(1).max(1);
    }

    /// 清空第四幕候选模型列表并作废在途请求。
    pub(in crate::runtime) fn reset_onboard_models(&mut self) {
        let had_state = self.pending_onboard_models_id.is_some()
            || self.onboard_models.loading
            || !self.onboard_models.models.is_empty()
            || !self.onboard_models.hint.is_empty();
        self.pending_onboard_models_id = None;
        self.onboard_models.loading = false;
        self.onboard_models.models.clear();
        self.onboard_models.hint.clear();
        if had_state {
            self.bump_onboard_models_seq();
        }
    }

    /// 校验当前开箱表单并在后台线程发起模型列表查询（进行中时忽略重复点击）。
    pub(in crate::runtime) fn start_onboard_models_fetch(
        &mut self,
        planet: &str,
        key: &str,
        base_url: &str,
    ) {
        if self.pending_onboard_models_id.is_some() {
            return;
        }
        if key.trim().is_empty() {
            self.onboard_models.loading = false;
            self.onboard_models.models.clear();
            self.onboard_models.hint = "请先填写 API 密钥".to_string();
            self.bump_onboard_models_seq();
            return;
        }
        let provider = match crate::llm_config::resolve_models_provider(None, planet, base_url, key)
        {
            Ok(provider) => provider,
            Err(msg) => {
                self.onboard_models.loading = false;
                self.onboard_models.models.clear();
                self.onboard_models.hint = msg;
                self.bump_onboard_models_seq();
                return;
            }
        };
        let req_id = self.next_onboard_models_id;
        self.next_onboard_models_id = req_id.wrapping_add(1).max(1);
        self.pending_onboard_models_id = Some(req_id);
        self.onboard_models.loading = true;
        self.onboard_models.hint = "正在获取模型列表…".to_string();
        self.bump_onboard_models_seq();
        let queued = self
            .worker
            .as_ref()
            .is_some_and(|w| w.list_models(req_id, provider));
        if !queued {
            self.pending_onboard_models_id = None;
            self.onboard_models.loading = false;
            self.onboard_models.hint = "后台线程不可用，请手动输入".to_string();
            self.bump_onboard_models_seq();
        }
    }

    /// 收尾后台模型列表查询，按请求序号丢弃过期结果。
    pub(in crate::runtime) fn finish_onboard_models(
        &mut self,
        req_id: u64,
        result: Result<Vec<String>, String>,
    ) {
        if self.pending_onboard_models_id != Some(req_id) {
            return;
        }
        self.pending_onboard_models_id = None;
        self.onboard_models.loading = false;
        match result {
            Ok(models) if models.is_empty() => {
                self.onboard_models.models.clear();
                self.onboard_models.hint = "未返回可用模型，请手动输入".to_string();
            }
            Ok(models) => {
                let count = models.len();
                self.onboard_models.models = models;
                self.onboard_models.hint = format!("已获取 {count} 个模型，可下拉选择或手动输入");
            }
            Err(msg) => {
                self.onboard_models.models.clear();
                self.onboard_models.hint = msg;
            }
        }
        self.bump_onboard_models_seq();
    }
}
