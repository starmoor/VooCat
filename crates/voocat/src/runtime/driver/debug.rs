//! 运行时调试面板的快照组装、4Hz 推送与双向编辑/动作触发轮询。

use whisker_core::{
    event::Event,
    gaze::GazeMode,
    geom::Point,
    pomodoro::{PomodoroCommand, PomodoroPhase, PomodoroPreset, PomodoroStatus},
    pose::BodyMode,
    terrain::{JumpEnvelope, SurfaceId},
    time::MonoMs,
    world::{DebugPatch, TerrainDebugSummary},
};
use whisker_platform::debug::{
    AmbientSlotSnapshot, DebugAction, DebugSnapshot, DebugTrigger, OverrideField,
};

use super::{brain::Memory, *};

#[derive(Debug, Clone, PartialEq, Eq)]
struct DebugTerrainKey {
    rev: u64,
    support: Option<SurfaceId>,
    pos: Point,
    window_terrain: bool,
    do_not_disturb: bool,
    env_bits: [u32; 6],
    max_jump_hops: usize,
}

/// 调试面板 4Hz 推送时的地形诊断摘要单槽缓存，静止且地形未变时跳过重复 Dijkstra。
#[derive(Debug, Clone)]
pub(in crate::runtime) struct DebugTerrainCache {
    key: DebugTerrainKey,
    summary: TerrainDebugSummary,
}

fn env_bits(env: JumpEnvelope) -> [u32; 6] {
    [
        env.up_max_y.to_bits(),
        env.up_max_dx.to_bits(),
        env.hop_min_dx.to_bits(),
        env.hop_max_dx.to_bits(),
        env.down_max_y.to_bits(),
        env.down_max_dx.to_bits(),
    ]
}

fn ov(value: f32, computed: f32, raw: Option<f32>) -> OverrideField<f32> {
    OverrideField {
        value,
        computed,
        overridden: raw.is_some(),
    }
}

/// 调试面板内置日志缓冲上限（行）。
const DEBUG_LOG_CAP: usize = 120;

/// 格式化番茄钟实时状态摘要（空闲 / 专注 / 暂停 / 休息）。
pub(crate) fn format_pomodoro_summary(status: &PomodoroStatus) -> String {
    if status.phase == PomodoroPhase::Idle {
        return "空闲".to_string();
    }
    let label = if status.paused {
        "暂停"
    } else if status.phase == PomodoroPhase::Focus {
        "专注"
    } else {
        "休息"
    };
    format!(
        "{label} {}（第 {} 轮）",
        status.remaining_label, status.cycle
    )
}

/// 格式化长期记忆分级只读计数摘要（绝不输出任何记忆正文）。
pub(crate) fn format_memory_summary(notes: &[String]) -> String {
    let (mut core, mut routine, mut summary) = (0usize, 0usize, 0usize);
    let core_tier = Memory::tier_of("[核心] ");
    let summary_tier = Memory::tier_of("早期记忆摘要：");
    for note in notes {
        let tier = Memory::tier_of(note);
        if tier == core_tier {
            core += 1;
        } else if tier == summary_tier {
            summary += 1;
        } else {
            routine += 1;
        }
    }
    format!(
        "共 {} 条（核心 {core} / 普通 {routine} / 摘要 {summary}）",
        notes.len()
    )
}

impl App {
    /// 追加一条带本地时间戳 `[HH:MM:SS] [tag] msg` 的调试日志。
    pub(in crate::runtime) fn push_debug_log(&mut self, tag: &str, msg: &str) {
        let secs = self.local_now().0;
        let line = format!(
            "[{:02}:{:02}:{:02}] [{tag}] {msg}",
            secs / 3600,
            (secs / 60) % 60,
            secs % 60
        );
        if self.debug_log.len() >= DEBUG_LOG_CAP {
            self.debug_log.pop_front();
        }
        self.debug_log.push_back(line);
        self.debug_log_text = self.debug_log.make_contiguous().join("\r\n");
        self.debug_log_seq = self.debug_log_seq.saturating_add(1);
    }

    pub(in crate::runtime) fn set_debug_feedback_tagged(
        &mut self,
        tag: &str,
        text: impl Into<String>,
    ) {
        let text = text.into();
        self.push_debug_log(tag, &text);
        self.debug_feedback_seq = self.debug_feedback_seq.saturating_add(1);
        self.debug_feedback = Some((self.debug_feedback_seq, text));
    }

    pub(in crate::runtime) fn set_debug_feedback(&mut self, text: impl Into<String>) {
        self.set_debug_feedback_tagged("debug", text);
    }

    /// 轮询调试窗口回传的编辑、清除覆写、动作直触与持久化调试开关指令。
    pub(in crate::runtime) fn poll_debug_window(&mut self) -> io::Result<()> {
        let actions = self.platform.drain_debug_actions();
        if actions.is_empty() {
            return Ok(());
        }
        let now = self.clock.mono();
        for action in actions {
            match action {
                DebugAction::Apply(edit) => {
                    let effects = self.world.apply_debug_patch(DebugPatch {
                        needs: edit.needs,
                        personality: edit.personality,
                        age_months: edit.age_months,
                        pos: edit.pos,
                        overrides: edit.overrides,
                    });
                    if !effects.is_empty() {
                        self.reset_fast_poll();
                        for effect in effects {
                            self.execute(effect)?;
                        }
                    }
                    self.set_debug_feedback("已应用调试修改（临时覆写仅内存生效）");
                }
                DebugAction::ClearOverrides => {
                    self.world.clear_debug_overrides();
                    self.set_debug_feedback("已清除所有临时覆写");
                }
                DebugAction::Trigger(trigger) => {
                    let msg = self.handle_debug_trigger(trigger, now)?;
                    self.logger.info("debug", &msg);
                    self.set_debug_feedback(msg);
                }
                DebugAction::SetWindowTerrain(on) => {
                    self.mutate_setting(|s| s.window_terrain = on);
                    let msg = if self.settings.window_terrain {
                        let _ = self.refresh_windows_for_menu(now);
                        "窗顶地形已开"
                    } else {
                        "窗顶地形已关（不再阻挡穿窗）"
                    };
                    self.logger.info("debug", msg);
                    self.set_debug_feedback(msg);
                }
                DebugAction::SetGazeAction(on) => {
                    let mode = if on {
                        GazeMode::Action
                    } else {
                        GazeMode::Cursor
                    };
                    self.mutate_setting(|s| s.gaze_mode = mode);
                    let msg = if on {
                        "眼神：配合动作（仅近距看鼠标）"
                    } else {
                        "眼神：跟随鼠标"
                    };
                    self.logger.info("debug", msg);
                    self.set_debug_feedback(msg);
                }
                DebugAction::ClearLog => {
                    self.debug_log.clear();
                    self.debug_log_text.clear();
                    self.debug_log_seq = self.debug_log_seq.saturating_add(1);
                    self.debug_feedback_seq = self.debug_feedback_seq.saturating_add(1);
                    self.debug_feedback = Some((self.debug_feedback_seq, "已清空调试日志".into()));
                }
                DebugAction::PomodoroStart25 => {
                    self.handle_debug_pomodoro(
                        PomodoroCommand::Start(PomodoroPreset::Classic.to_config()),
                        "番茄钟已开始（25/5）",
                    )?;
                }
                DebugAction::PomodoroTogglePause => {
                    let st = self.world.pomodoro_status(now);
                    if st.phase == PomodoroPhase::Idle {
                        self.set_debug_feedback("番茄钟未运行");
                    } else if st.paused {
                        self.handle_debug_pomodoro(PomodoroCommand::Resume, "番茄钟已继续")?;
                    } else {
                        self.handle_debug_pomodoro(PomodoroCommand::Pause, "番茄钟已暂停")?;
                    }
                }
                DebugAction::PomodoroSkip => {
                    self.handle_debug_pomodoro(PomodoroCommand::Skip, "番茄钟已跳过当前阶段")?;
                }
                DebugAction::PomodoroStop => {
                    self.handle_debug_pomodoro(PomodoroCommand::Stop, "番茄钟已停止")?;
                }
            }
        }
        self.maybe_update_debug_window(now, true);
        Ok(())
    }

    fn handle_debug_pomodoro(&mut self, cmd: PomodoroCommand, feedback: &str) -> io::Result<()> {
        self.feed(vec![Event::Pomodoro(cmd)])?;
        self.logger.info("debug", feedback);
        self.set_debug_feedback(feedback);
        Ok(())
    }

    fn run_debug_effects(&mut self, effects: Vec<whisker_core::effect::Effect>) -> io::Result<()> {
        if !effects.is_empty() {
            self.reset_fast_poll();
            for effect in effects {
                self.execute(effect)?;
            }
        }
        Ok(())
    }

    fn handle_debug_trigger(&mut self, trigger: DebugTrigger, now: MonoMs) -> io::Result<String> {
        let unwrap_msg = |res: Result<String, String>| match res {
            Ok(m) | Err(m) => m,
        };
        let msg = match trigger {
            DebugTrigger::WalkLeft => unwrap_msg(self.trigger_walk(-1, now)),
            DebugTrigger::WalkRight => unwrap_msg(self.trigger_walk(1, now)),
            DebugTrigger::JumpUp => unwrap_msg(self.trigger_jump_direction(true, now)),
            DebugTrigger::JumpDown => unwrap_msg(self.trigger_jump_direction(false, now)),
            DebugTrigger::JumpHighest => unwrap_msg(self.trigger_jump_highest(now)),
            DebugTrigger::JumpFloor => unwrap_msg(self.trigger_jump_floor(now)),
            DebugTrigger::Peek => {
                let _ = self.refresh_windows_for_menu(now);
                match self.world.debug_trigger_behavior(Behavior::Peek, now) {
                    Ok(effects) => {
                        self.run_debug_effects(effects)?;
                        if self.world.behavior() == Behavior::Peek {
                            "已触发：探头".to_string()
                        } else {
                            "正在走向窗口边缘探头".to_string()
                        }
                    }
                    Err(err) => err.to_string(),
                }
            }
            DebugTrigger::ClearCooldowns => {
                self.world.clear_action_cooldowns();
                "已清空动作冷却与近期跳窗降权".to_string()
            }
            DebugTrigger::RefreshTerrain => {
                if self.windows_override.is_some() {
                    "注入窗口模式下不刷新真实窗口".to_string()
                } else if self.refresh_windows_for_menu(now) {
                    let count = self
                        .world
                        .terrain()
                        .platforms()
                        .iter()
                        .filter(|p| !p.id.is_work_floor())
                        .count();
                    format!("已刷新地形（{count} 个窗台）")
                } else {
                    "刷新地形失败，沿用上次快照（详见日志）".to_string()
                }
            }
            other => {
                let target = match other {
                    DebugTrigger::Groom => Behavior::Groom,
                    DebugTrigger::Yawn => Behavior::Yawn,
                    DebugTrigger::Stretch => Behavior::Stretch,
                    DebugTrigger::Type => Behavior::Type,
                    DebugTrigger::Knead => Behavior::Knead,
                    DebugTrigger::Pounce => Behavior::Pounce,
                    DebugTrigger::Watch => Behavior::Watch,
                    DebugTrigger::Sleep => Behavior::Sleep,
                    DebugTrigger::Idle => Behavior::Idle,
                    _ => unreachable!(),
                };
                match self.world.debug_trigger_behavior(target, now) {
                    Ok(effects) => {
                        self.run_debug_effects(effects)?;
                        format!("已触发：{}", target.label())
                    }
                    Err(err) => err.to_string(),
                }
            }
        };
        Ok(msg)
    }

    fn cached_terrain_debug_summary(
        &mut self,
        now: MonoMs,
        eff_env: JumpEnvelope,
        max_jump_hops: usize,
    ) -> TerrainDebugSummary {
        let key = DebugTerrainKey {
            rev: self.world.terrain().revision(),
            support: self.world.support(),
            pos: self.world.pos,
            window_terrain: self.world.window_terrain(),
            do_not_disturb: self.world.do_not_disturb(),
            env_bits: env_bits(eff_env),
            max_jump_hops,
        };
        if let Some(cache) = self.debug_terrain_cache.as_ref()
            && cache.key == key
        {
            return cache.summary.clone();
        }
        let summary = self.world.terrain_debug_summary(now);
        self.debug_terrain_cache = Some(DebugTerrainCache {
            key,
            summary: summary.clone(),
        });
        summary
    }

    /// 仅在调试窗口显示时按约 4Hz 推送实时快照；刚打开或刚操作时强制立刻推送一次。
    pub(in crate::runtime) fn maybe_update_debug_window(&mut self, now: MonoMs, force: bool) {
        if !self.platform.is_debug_window_open() {
            return;
        }
        if !force && now.0.saturating_sub(self.last_debug_push.0) < 250 {
            return;
        }
        self.last_debug_push = now;
        let needs = self.world.needs();
        let p = self.world.personality();
        let overrides = self.world.debug_overrides();
        let base_env = self.world.base_jump_envelope();
        let eff_env = self.world.effective_jump_envelope();
        let base_w = self.world.base_action_weights(now);
        let eff_w = self.world.effective_action_weights(now);
        let pool = self.world.ambient_pool_debug(now);
        let raw_w = [
            overrides.weight_walk,
            overrides.weight_jump,
            overrides.weight_groom,
            overrides.weight_yawn,
            overrides.weight_idle,
        ];
        let ambient = std::array::from_fn(|i| {
            let slot = &pool.slots[i];
            let action = slot.action;
            AmbientSlotSnapshot {
                label: action.label().to_string(),
                weight: ov(
                    eff_w.for_action(action),
                    base_w.for_action(action),
                    raw_w[i],
                ),
                eligible: slot.eligible,
                pct: slot.pct,
                reason: slot.reason.clone(),
            }
        });
        let max_jump_hops = self.world.effective_max_jump_hops();
        let terrain = self.cached_terrain_debug_summary(now, eff_env, max_jump_hops);
        let pose = self.world.pose(now);
        let mode = match pose.mode {
            BodyMode::Stand => "站姿",
            BodyMode::Sit => "坐姿",
            BodyMode::Lie => "趴姿",
        };
        let gaze_mode = match self.world.gaze_mode() {
            GazeMode::Action => "配合动作",
            GazeMode::Cursor => "跟随鼠标",
        };
        let perc = self.world.perception();
        let mem = self.platform.memory().ok();
        let affect = self.world.affect();
        let pomodoro_summary = format_pomodoro_summary(&self.world.pomodoro_status(now));
        let memory_notes = self
            .brain
            .as_ref()
            .map_or(self.memory_without_brain.notes.as_slice(), |b| {
                b.memory.notes.as_slice()
            });
        let memory_summary = format_memory_summary(memory_notes);
        let snap = DebugSnapshot {
            id: self.id.clone(),
            behavior: self.world.behavior().label().to_string(),
            mode: mode.to_string(),
            fps: self.current_fps,
            pos: (self.world.pos.x, self.world.pos.y),
            scale: self.scale,
            hunger: needs.hunger,
            thirst: needs.thirst,
            fatigue: needs.fatigue,
            fatness: needs.weight,
            health: needs.health,
            muscle: needs.muscle,
            happiness: needs.happiness,
            mood: ov(
                self.world.mood(),
                self.world.computed_mood(),
                overrides.mood,
            ),
            body_weight_kg: ov(
                self.world.effective_body_weight_kg(),
                self.world.computed_body_weight_kg(),
                overrides.body_weight_kg,
            ),
            personality_label: self.world.personality_label().to_string(),
            temperament: p.temperament,
            affectionate: p.affectionate,
            curious: p.curious,
            effective_lively: self.world.effective_lively(),
            effective_lazy: self.world.effective_lazy(),
            age_months: self.world.age_months(),
            breed_label: self.world.breed().short_label().to_string(),
            affect: [affect.joy, affect.fear, affect.anger],
            affect_label: affect.label().to_string(),
            use_fixed_jump_envelope: overrides.use_fixed_jump_envelope,
            max_jump_hops: self.world.effective_max_jump_hops(),
            up_max_y: ov(eff_env.up_max_y, base_env.up_max_y, overrides.up_max_y),
            up_max_dx: ov(eff_env.up_max_dx, base_env.up_max_dx, overrides.up_max_dx),
            hop_min_dx: ov(
                eff_env.hop_min_dx,
                base_env.hop_min_dx,
                overrides.hop_min_dx,
            ),
            hop_max_dx: ov(
                eff_env.hop_max_dx,
                base_env.hop_max_dx,
                overrides.hop_max_dx,
            ),
            down_max_y: ov(
                eff_env.down_max_y,
                base_env.down_max_y,
                overrides.down_max_y,
            ),
            down_max_dx: ov(
                eff_env.down_max_dx,
                base_env.down_max_dx,
                overrides.down_max_dx,
            ),
            use_fixed_action_weights: overrides.use_fixed_action_weights,
            window_pass_mode: overrides.window_pass_mode,
            allow_pass_without_exit: overrides.allow_pass_without_exit,
            ambient,
            support_label: terrain.support_label,
            support_y: terrain.support_y,
            foot: (terrain.foot.x, terrain.foot.y),
            window_platforms: terrain.window_platforms,
            min_jump_y: terrain.min_jump_y,
            highest_reachable_y: terrain.highest_reachable_y,
            nearest_unreachable: terrain.nearest_unreachable,
            window_terrain: self.world.window_terrain(),
            gaze_action: self.world.gaze_mode() == GazeMode::Action,
            do_not_disturb: self.world.do_not_disturb(),
            gaze_mode: gaze_mode.to_string(),
            presence: perc.presence.label().to_string(),
            work_minutes: self.world.work_ms() / 60_000,
            focus_app: perc.focus.as_ref().map(|f| f.app.clone()),
            cover_phase: self.world.cover_phase().label().to_string(),
            peers: self.world.peers().len(),
            working_set_mb: mem
                .as_ref()
                .map(|m| m.working_set_bytes as f32 / (1024.0 * 1024.0)),
            private_mb: mem
                .as_ref()
                .map(|m| m.private_bytes as f32 / (1024.0 * 1024.0)),
            pomodoro_summary,
            memory_summary,
            log: (self.debug_log_seq, self.debug_log_text.clone()),
            feedback: self.debug_feedback.clone(),
        };
        self.platform.update_debug_window(&snap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whisker_core::pomodoro::Pomodoro;

    #[test]
    fn pomodoro_summary_formats_idle_focus_paused_and_break() {
        let mut p = Pomodoro::new();
        assert_eq!(format_pomodoro_summary(&p.status(MonoMs(0))), "空闲");
        p.start(PomodoroPreset::Classic, MonoMs(1_000));
        assert_eq!(
            format_pomodoro_summary(&p.status(MonoMs(49_000))),
            "专注 24:12（第 1 轮）"
        );
        assert!(p.pause(MonoMs(1_000 + 6 * 60_000 + 55_000)));
        assert_eq!(
            format_pomodoro_summary(&p.status(MonoMs(999_999))),
            "暂停 18:05（第 1 轮）"
        );
        assert!(p.resume(MonoMs(1_000_000)));
        p.skip(MonoMs(1_000_000));
        assert_eq!(
            format_pomodoro_summary(&p.status(MonoMs(1_010_000))),
            "休息 04:50（第 1 轮）"
        );
    }

    #[test]
    fn memory_summary_counts_tiers_without_leaking_note_text() {
        let notes = vec![
            "[核心] 叫我阿星".to_string(),
            "喜欢喝乌龙茶".to_string(),
            "今天下午写代码".to_string(),
            "刚去倒了杯水".to_string(),
            "早期记忆摘要：昨天去了公园".to_string(),
        ];
        let summary = format_memory_summary(&notes);
        assert_eq!(summary, "共 5 条（核心 2 / 普通 2 / 摘要 1）");
        for secret in ["阿星", "乌龙茶", "写代码", "倒了杯水", "公园"] {
            assert!(!summary.contains(secret), "摘要不得泄露原文：{summary}");
        }
    }
}
