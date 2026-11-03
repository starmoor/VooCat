//! 运行时首次开箱输入窗轮询、提交与状态同步方法。

use super::*;

impl App {
    /// 把平台开箱输入窗的动作转成内核输入。
    pub(in crate::runtime) fn poll_onboard_ui(&mut self) -> io::Result<()> {
        use whisker_core::onboard::OnboardInput;
        use whisker_platform::onboard::OnboardUiAction;
        let actions = self.platform.drain_onboard_ui_actions();
        for action in actions {
            match action {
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
                OnboardUiAction::CallKeep => {
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::CallKeep,
                    }])?;
                }
                OnboardUiAction::CallSkip => {
                    self.pending_onboard_call = None;
                    self.feed(vec![Event::OnboardInput {
                        input: OnboardInput::CallSkip,
                    }])?;
                }
            }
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

    /// 把内核开箱 UI 快照同步到平台层输入窗，状态没变就不重刷。
    pub(in crate::runtime) fn sync_onboard_ui(&mut self) {
        use whisker_core::onboard::OnboardAct;
        use whisker_platform::onboard::OnboardUiMode;
        if !self.world.is_onboarding() {
            self.pending_onboard_call = None;
        }
        let desired = match self.world.onboard_ui() {
            Some(snap) if snap.act == OnboardAct::Nameplate => OnboardUiMode::Nameplate {
                hint: snap.hint,
                anchor: self.world.pos,
            },
            Some(snap) if snap.act == OnboardAct::Call => OnboardUiMode::Call {
                busy: snap.call_busy,
                ask_keep: snap.call_ask_keep,
                hint: snap.hint,
                anchor: self.world.pos,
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
