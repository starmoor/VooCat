//! 运行时首次开箱输入窗轮询、提交与状态同步方法。

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// 第一幕「换一张」单调递增序号，确保同一毫秒内连点也能生成不同随机种子。
static NOTE_SHUFFLE_SEQ: AtomicU64 = AtomicU64::new(0);

impl App {
    /// 把平台开箱输入窗的动作转成内核输入。
    pub(in crate::runtime) fn poll_onboard_ui(&mut self) -> io::Result<()> {
        use whisker_core::onboard::OnboardInput;
        use whisker_platform::onboard::{OnboardUiAction, age_tenths_to_months};
        let actions = self.platform.drain_onboard_ui_actions();
        for action in actions {
            match action {
                OnboardUiAction::NoteShuffle => {
                    let seq = NOTE_SHUFFLE_SEQ.fetch_add(1, Ordering::Relaxed);
                    let seed = self.clock.mono().0.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                        ^ seq.wrapping_add(1).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    self.feed_note_meta_input(OnboardInput::ShuffleNote { seed })?;
                }
                OnboardUiAction::NoteSet { breed, age_tenths } => {
                    let Some(breed) = whisker_core::stats::Breed::parse(&breed) else {
                        continue;
                    };
                    let age_months = age_tenths_to_months(age_tenths);
                    self.feed_note_meta_input(OnboardInput::SetNoteMeta { breed, age_months })?;
                }
                OnboardUiAction::NameFocus => {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::FocusNameplate,
                    }])?;
                }
                OnboardUiAction::NameComposeTick => {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::NameComposeTick,
                    }])?;
                }
                OnboardUiAction::NameChanged(raw) => {
                    self.submit_onboard_name(&raw, false)?;
                }
                OnboardUiAction::NameConfirm(raw) => {
                    self.submit_onboard_name(&raw, true)?;
                }
                OnboardUiAction::NameSkip => {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::SkipName,
                    }])?;
                }
                OnboardUiAction::CallSubmit {
                    planet,
                    key,
                    base_url,
                    model,
                } => {
                    let Some(planet) = crate::onboard::Planet::parse(&planet) else {
                        self.feed(vec![Event::OnboardInput {
                            input: OnboardInput::CallValidationError {
                                line: "这颗星球没听过".into(),
                            },
                        }])?;
                        continue;
                    };
                    self.submit_onboard_call(crate::onboard::Call {
                        planet,
                        key,
                        base_url,
                        model,
                    })?;
                }
                OnboardUiAction::CallFetchModels {
                    planet,
                    key,
                    base_url,
                } => {
                    self.start_onboard_models_fetch(&planet, &key, &base_url);
                }
                OnboardUiAction::CallPlanetChanged => {
                    self.reset_onboard_models();
                }
                OnboardUiAction::CallKeep => {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::CallKeep,
                    }])?;
                }
                OnboardUiAction::CallSkip => {
                    self.pending_onboard_call = None;
                    self.reset_onboard_models();
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::CallSkip,
                    }])?;
                }
            }
        }
        Ok(())
    }

    /// 派发第一幕便签变更事件；仅当 `World` 品种或月龄实际变化时落盘（重播模式内核不改动 `World`）。
    fn feed_note_meta_input(
        &mut self,
        input: whisker_core::onboard::OnboardInput,
    ) -> io::Result<()> {
        let prev_breed = self.world.breed();
        let prev_age = self.world.age_months();
        self.feed(vec![Event::OnboardInput { input }])?;
        if self.world.breed() != prev_breed
            || self.world.age_months().to_bits() != prev_age.to_bits()
        {
            self.save_profile();
        }
        Ok(())
    }

    /// 校验第三幕名字输入并喂给状态机（Win32 输入框与 `sim-text` 共用）。
    pub(in crate::runtime) fn submit_onboard_name(
        &mut self,
        raw: &str,
        confirm: bool,
    ) -> io::Result<()> {
        use whisker_core::onboard::OnboardInput;
        match crate::onboard::check_name(raw, self.font.as_ref()) {
            Ok(clean) => {
                if confirm {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::ConfirmName { name: clean },
                    }])
                } else {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::SetNameText {
                            text: clean,
                            error_line: None,
                        },
                    }])
                }
            }
            Err(problem) => {
                let error_line = problem.line().map(str::to_string);
                let text = if matches!(problem, crate::onboard::NameProblem::Empty) {
                    String::new()
                } else {
                    raw.trim().to_string()
                };
                self.feed(vec![Event::OnboardInput {
                    input: OnboardInput::SetNameText { text, error_line },
                }])
            }
        }
    }

    /// 校验第四幕呼叫表单并投递后台探活（Win32 表单与 `sim-call` 共用）。
    pub(in crate::runtime) fn submit_onboard_call(
        &mut self,
        call: crate::onboard::Call,
    ) -> io::Result<()> {
        use whisker_core::onboard::OnboardInput;
        if self.world.onboard_ui().is_some_and(|u| u.call_busy) {
            return Ok(());
        }
        let provider = match call.to_provider() {
            Ok(provider) => provider,
            Err(line) => {
                return self.feed(vec![Event::OnboardInput {
                    input: OnboardInput::CallValidationError {
                        line: line.to_string(),
                    },
                }]);
            }
        };
        let req_id = self.next_onboard_ping_id;
        self.next_onboard_ping_id = self.next_onboard_ping_id.wrapping_add(1).max(1);
        self.pending_onboard_call = Some((req_id, call));
        self.feed(vec![Event::OnboardInput {
            input: OnboardInput::CallStart,
        }])?;
        let queued = self
            .worker
            .as_ref()
            .is_some_and(|w| w.ping_llm(req_id, provider));
        if !queued {
            self.pending_onboard_call = None;
            self.feed(vec![Event::OnboardInput {
                input: OnboardInput::CallPingResult {
                    passed: false,
                    ask_keep: false,
                    line: "后台线程不在，呼叫发不出去".into(),
                },
            }])?;
        }
        Ok(())
    }

    fn bump_onboard_models_seq(&mut self) {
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

    /// 把内核开箱 UI 快照同步到平台层输入窗，状态没变就不重刷。
    pub(in crate::runtime) fn sync_onboard_ui(&mut self) {
        use whisker_core::onboard::OnboardAct;
        use whisker_platform::onboard::{OnboardUiMode, age_months_to_tenths};
        if !self.world.is_onboarding() {
            self.pending_onboard_call = None;
        }
        if self
            .world
            .onboard_ui()
            .is_none_or(|snap| snap.act != OnboardAct::Call)
        {
            self.reset_onboard_models();
        }
        let desired = match self.world.onboard_ui() {
            Some(snap) if snap.act == OnboardAct::Package && snap.can_edit_note => {
                let breed = self.world.breed();
                OnboardUiMode::Package {
                    breed: breed.as_str().to_string(),
                    breed_label: breed.short_label().to_string(),
                    age_tenths: age_months_to_tenths(self.world.age_months()),
                    anchor: self.world.pos,
                }
            }
            Some(snap) if snap.act == OnboardAct::Nameplate => OnboardUiMode::Nameplate {
                hint: snap.hint,
                anchor: self.world.pos,
            },
            Some(snap) if snap.act == OnboardAct::Call => OnboardUiMode::Call {
                busy: snap.call_busy,
                ask_keep: snap.call_ask_keep,
                hint: snap.hint,
                anchor: self.world.pos,
                models: self.onboard_models.clone(),
            },
            _ => OnboardUiMode::Hidden,
        };
        if desired != self.last_onboard_ui {
            self.platform.sync_onboard_ui(&desired);
            self.last_onboard_ui = desired;
        }
    }

    /// 第三幕铭牌阶段点击宠物主窗时，把键盘焦点切回透明铭牌输入窗并通知状态机。
    pub(super) fn focus_nameplate_if_active(&mut self, events: &mut Vec<Event>) -> bool {
        if self
            .world
            .onboard_ui()
            .is_some_and(|u| u.act == whisker_core::onboard::OnboardAct::Nameplate)
        {
            self.platform.focus_onboard_nameplate();
            events.push(Event::OnboardInput {
                input: whisker_core::onboard::OnboardInput::FocusNameplate,
            });
            return true;
        }
        false
    }
}
