//! 领养纪念日、固定节假日彩蛋与久坐/深夜轻柔关怀的运行时周期接线。

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::UNIX_EPOCH,
};

use whisker_core::{
    behavior::SpeechKind,
    time::{LocalDay, MonoMs, UnixMs, local_parts},
    world::{CareNudge, CareNudgeEngine, CareNudgeInput},
};

use super::*;

/// 运行态主动关怀轮询最小间隔（毫秒，30 秒）。
const CARE_POLL_INTERVAL_MS: u64 = 30_000;
/// 进程刚启动时的静默缓冲时长（毫秒，5 秒），避免启动首拍抢占问候或提醒气泡。
const CARE_INITIAL_DELAY_MS: u64 = 5_000;
/// 判定用户暂时离开并重置连续活跃计时的空闲阈值（毫秒，5 分钟）。
const CARE_IDLE_RESET_MS: u64 = 5 * 60 * 1_000;
/// 关怀气泡停留时长（毫秒）。
const CARE_BUBBLE_MS: u64 = 6_000;

#[derive(Debug, Default)]
struct CareRuntimeState {
    engine: CareNudgeEngine,
    last_poll_mono: Option<MonoMs>,
    adopted_day_cache: Option<(LocalDay, Option<LocalDay>)>,
    active_streak_start: Option<MonoMs>,
}

fn care_states() -> &'static Mutex<HashMap<String, CareRuntimeState>> {
    static STATES: OnceLock<Mutex<HashMap<String, CareRuntimeState>>> = OnceLock::new();
    STATES.get_or_init(|| Mutex::new(HashMap::new()))
}

impl App {
    /// 运行时周期评估纪念日/节假日彩蛋与久坐/深夜关怀；命中且未受静默门控拦截时输出克制暖心气泡。
    pub(in crate::runtime) fn poll_care_nudges(&mut self) {
        let now = self.clock.mono();
        if now.0 < CARE_INITIAL_DELAY_MS {
            return;
        }
        let should_run = {
            let mut map = care_states().lock().unwrap_or_else(|e| e.into_inner());
            let state = map.entry(self.id.clone()).or_default();
            if state
                .last_poll_mono
                .is_some_and(|prev| now.0.saturating_sub(prev.0) < CARE_POLL_INTERVAL_MS)
            {
                false
            } else {
                state.last_poll_mono = Some(now);
                true
            }
        };
        if !should_run {
            return;
        }
        let offset = self.local_offset(now);
        let (today, tod) = local_parts(self.clock.unix(), offset);
        let local_hour = (tod.0 / 3600).min(23) as u8;
        let local_minute = ((tod.0 % 3600) / 60).min(59) as u8;
        let idle_ms = self.platform.last_input_ms().unwrap_or(0);
        let continuous_active_mins = self.update_active_streak_mins(now, idle_ms);
        let adopted_day = self.cached_adopted_day(today, offset);
        let _ = self.evaluate_care_nudge_with(
            today,
            local_hour,
            local_minute,
            adopted_day,
            continuous_active_mins,
            now,
        );
    }

    /// 按显式日期、时分、领养日期与连续活跃分钟数执行一次关怀判定并投递气泡（供运行时与单测共用）。
    pub(in crate::runtime) fn evaluate_care_nudge_with(
        &mut self,
        today: LocalDay,
        local_hour: u8,
        local_minute: u8,
        adopted_day: Option<LocalDay>,
        continuous_active_mins: u32,
        now: MonoMs,
    ) -> Option<CareNudge> {
        if self.quick_chat_blocked()
            || self.active_reminder.is_some()
            || self.has_ack_required_bubble(now)
            || self.world.speech(now).is_some()
        {
            return None;
        }
        let gates = self.world.care_quiet_gates();
        let input = CareNudgeInput {
            today,
            local_hour,
            local_minute,
            adopted_day,
            continuous_active_mins,
            now,
            gates,
        };
        let nudge = {
            let mut map = care_states().lock().unwrap_or_else(|e| e.into_inner());
            let state = map.entry(self.id.clone()).or_default();
            state.engine.evaluate(input)
        }?;
        self.world.say_with_kind(
            nudge.message.to_string(),
            SpeechKind::Passive,
            now,
            CARE_BUBBLE_MS,
        );
        self.logger.info(
            "care",
            &format!("触发主动关怀 {:?}：{}", nudge.kind, nudge.message),
        );
        Some(nudge)
    }

    fn update_active_streak_mins(&self, now: MonoMs, idle_ms: u64) -> u32 {
        let mut map = care_states().lock().unwrap_or_else(|e| e.into_inner());
        let state = map.entry(self.id.clone()).or_default();
        if idle_ms >= CARE_IDLE_RESET_MS {
            state.active_streak_start = None;
            return 0;
        }
        let start = *state.active_streak_start.get_or_insert(now);
        (now.0.saturating_sub(start.0) / 60_000) as u32
    }

    fn cached_adopted_day(&self, today: LocalDay, offset_secs: i32) -> Option<LocalDay> {
        {
            let map = care_states().lock().unwrap_or_else(|e| e.into_inner());
            if let Some(state) = map.get(&self.id)
                && let Some((cached_today, day)) = state.adopted_day_cache
                && cached_today == today
            {
                return day;
            }
        }
        let derived = self.derive_adopted_day(offset_secs);
        let mut map = care_states().lock().unwrap_or_else(|e| e.into_inner());
        let state = map.entry(self.id.clone()).or_default();
        state.adopted_day_cache = Some((today, derived));
        derived
    }

    /// 从最早使用日志文件名或 `profile.json` 创建/修改时间推导首次领养日期。
    fn derive_adopted_day(&self, offset_secs: i32) -> Option<LocalDay> {
        let usage_dir = self.dirs.shared_dir().join("usage");
        let earliest_usage = std::fs::read_dir(&usage_dir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let name = e.file_name();
                let stem = name.to_str()?.strip_suffix(".jsonl")?;
                parse_ymd_local_day(stem)
            })
            .min();
        if earliest_usage.is_some() {
            return earliest_usage;
        }
        let meta = std::fs::metadata(&self.profile_path).ok()?;
        let ts = meta.created().or_else(|_| meta.modified()).ok()?;
        let dur = ts.duration_since(UNIX_EPOCH).ok()?;
        let (day, _) = local_parts(UnixMs(dur.as_millis() as u64), offset_secs);
        Some(day)
    }

    #[cfg(test)]
    pub(in crate::runtime) fn reset_care_runtime_state(&self) {
        let mut map = care_states().lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&self.id);
    }
}

fn parse_ymd_local_day(stem: &str) -> Option<LocalDay> {
    let mut parts = stem.split('-');
    let y: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) || y > 9999 {
        return None;
    }
    Some(LocalDay(y * 10_000 + m * 100 + d))
}
