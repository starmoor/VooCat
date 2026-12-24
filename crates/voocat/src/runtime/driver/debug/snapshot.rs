//! 调试面板 4Hz 快照组装与地形诊断摘要单槽缓存。

use whisker_core::{
    gaze::GazeMode,
    geom::Point,
    pose::BodyMode,
    terrain::{JumpEnvelope, SurfaceId},
    time::MonoMs,
    world::TerrainDebugSummary,
};
use whisker_platform::debug::{AmbientSlotSnapshot, DebugSnapshot, OverrideField};

use super::{App, format_memory_summary, format_pomodoro_summary};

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

impl App {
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
        let snap = self.build_debug_snapshot(now);
        self.platform.update_debug_window(&snap);
    }

    /// 组装调试面板实时快照（含互动意愿与微天气同步状态）。
    pub(in crate::runtime) fn build_debug_snapshot(&mut self, now: MonoMs) -> DebugSnapshot {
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
        let engagement = self.world.engagement_snapshot();
        let weather_sync_summary = self.weather_sync_summary();
        let bio = self.build_bio_debug_snapshot();
        DebugSnapshot {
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
            engagement_willingness: engagement.engagement_willingness,
            playfulness: engagement.playfulness,
            mood_score: engagement.mood_score,
            lively_norm: engagement.lively_norm,
            curious_norm: engagement.curious_norm,
            affectionate_norm: engagement.affectionate_norm,
            hand_play_reaction: engagement.hand_play_reaction.as_str().to_string(),
            hand_play_active: engagement.hand_play_active,
            stationary_lock: engagement.stationary_lock,
            weather_sync_summary,
            log: (self.debug_log_seq, self.debug_log_text.clone()),
            feedback: self.debug_feedback.clone(),
            bio,
        }
    }
}
