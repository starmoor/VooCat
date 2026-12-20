//! 桌面微天气非阻塞后台同步与调试摘要：接入 `voocat::weather_sync::WeatherSyncer`，按冷却周期轮询实况并静默降级异常。

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::Instant,
};

use voocat::weather_sync::{WeatherQuery, WeatherSyncSnapshot, WeatherSyncer};
use whisker_core::event::{Event, WeatherKind};
use whisker_platform::settings::{WeatherModeSetting, normalize_weather_city};

use super::App;

struct WeatherSyncRuntime {
    syncer: WeatherSyncer,
    city: String,
    last_summary: String,
}

impl WeatherSyncRuntime {
    fn new(city: String) -> Self {
        let last_summary = if city.is_empty() {
            "实时同步(未设城市)".to_string()
        } else {
            "实时同步(待同步)".to_string()
        };
        Self {
            syncer: WeatherSyncer::default(),
            city,
            last_summary,
        }
    }
}

fn weather_sync_registry() -> &'static Mutex<HashMap<String, WeatherSyncRuntime>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, WeatherSyncRuntime>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn weather_kind_label(kind: WeatherKind) -> &'static str {
    match kind {
        WeatherKind::Clear => "晴",
        WeatherKind::Sunbeam => "晴光",
        WeatherKind::Rain => "细雨",
        WeatherKind::Snow => "飘雪",
        WeatherKind::Leaves => "落叶",
    }
}

fn format_snapshot_summary(snap: &WeatherSyncSnapshot) -> String {
    let label = if snap.location_label.trim().is_empty() {
        "实况"
    } else {
        snap.location_label.trim()
    };
    let kind = weather_kind_label(snap.kind);
    match snap.temperature_c {
        Some(t) => format!("{label} {kind} {t:.0}℃"),
        None => format!("{label} {kind}"),
    }
}

impl App {
    /// 非阻塞轮询实时天气同步器；仅在 `LiveSync` 且城市非空时按冷却触发并在收到结果后派发 `Event::Weather`。
    pub(super) fn poll_weather_sync(&mut self) {
        if self.settings.weather_mode != WeatherModeSetting::LiveSync {
            return;
        }
        let city = normalize_weather_city(&self.settings.weather_city);
        if city.is_empty() {
            return;
        }
        let now = Instant::now();
        let snap = {
            let mut map = weather_sync_registry()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let entry = map
                .entry(self.id.clone())
                .or_insert_with(|| WeatherSyncRuntime::new(city.clone()));
            if entry.city != city {
                *entry = WeatherSyncRuntime::new(city.clone());
            }
            if entry
                .syncer
                .maybe_trigger(&WeatherQuery::City(city.clone()), now)
                && entry.last_summary.starts_with("实时同步(")
            {
                entry.last_summary = format!("实时同步({city} 同步中)");
            }
            let polled = entry.syncer.poll();
            if let Some(ref s) = polled {
                entry.last_summary = format_snapshot_summary(s);
            }
            polled
        };
        if let Some(s) = snap {
            self.apply_synced_weather(s.kind);
        }
    }

    /// 设置保存后处理天气模式、手动类型或城市名变更；切换至 `Off`/`Manual` 立刻生效，切入 `LiveSync` 或换城则重置同步器。
    pub(in crate::runtime) fn on_weather_settings_changed(
        &mut self,
        prev_mode: WeatherModeSetting,
        prev_manual: WeatherKind,
        prev_city: &str,
    ) {
        let mode = self.settings.weather_mode;
        let manual = self.settings.weather_manual;
        let city = normalize_weather_city(&self.settings.weather_city);
        let prev_city = normalize_weather_city(prev_city);
        if mode == prev_mode && manual == prev_manual && city == prev_city {
            return;
        }
        match mode {
            WeatherModeSetting::Off => {
                let mut map = weather_sync_registry()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                map.remove(&self.id);
                drop(map);
                self.apply_synced_weather(WeatherKind::Clear);
            }
            WeatherModeSetting::Manual => {
                let mut map = weather_sync_registry()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                map.remove(&self.id);
                drop(map);
                self.apply_synced_weather(manual);
            }
            WeatherModeSetting::LiveSync => {
                let mut map = weather_sync_registry()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                map.insert(self.id.clone(), WeatherSyncRuntime::new(city.clone()));
                drop(map);
                if city.is_empty() {
                    self.apply_synced_weather(WeatherKind::Clear);
                }
            }
        }
    }

    /// 供调试面板展示的当前微天气同步摘要。
    pub(super) fn weather_sync_summary(&self) -> String {
        match self.settings.weather_mode {
            WeatherModeSetting::Off => "关闭".to_string(),
            WeatherModeSetting::Manual => {
                format!("手动({})", weather_kind_label(self.settings.weather_manual))
            }
            WeatherModeSetting::LiveSync => {
                let city = normalize_weather_city(&self.settings.weather_city);
                if city.is_empty() {
                    return "实时同步(未设城市)".to_string();
                }
                let map = weather_sync_registry()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                map.get(&self.id)
                    .filter(|entry| entry.city == city)
                    .map(|entry| entry.last_summary.clone())
                    .unwrap_or_else(|| format!("实时同步({city} 待同步)"))
            }
        }
    }

    fn apply_synced_weather(&mut self, kind: WeatherKind) {
        let now = self.clock.mono();
        self.world.note_mono(now);
        let _ = self.feed(vec![Event::Weather(kind)]);
        self.sync_ambient_audio();
    }

    /// 测试专用：使用离线 mock HTTP 拉取函数触发一次同步（不发起真实网络请求）。
    #[cfg(test)]
    pub(in crate::runtime) fn trigger_weather_sync_with<F>(
        &mut self,
        now: Instant,
        fetch: F,
    ) -> bool
    where
        F: FnMut(&str) -> Option<String> + Send + 'static,
    {
        if self.settings.weather_mode != WeatherModeSetting::LiveSync {
            return false;
        }
        let city = normalize_weather_city(&self.settings.weather_city);
        if city.is_empty() {
            return false;
        }
        let mut map = weather_sync_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let entry = map
            .entry(self.id.clone())
            .or_insert_with(|| WeatherSyncRuntime::new(city.clone()));
        if entry.city != city {
            *entry = WeatherSyncRuntime::new(city.clone());
        }
        let started =
            entry
                .syncer
                .maybe_trigger_with(&WeatherQuery::City(city.clone()), now, fetch);
        if started && entry.last_summary.starts_with("实时同步(") {
            entry.last_summary = format!("实时同步({city} 同步中)");
        }
        started
    }

    /// 测试专用：轮询同步器结果并在拿到实况快照时更新内核天气与环境音。
    #[cfg(test)]
    pub(in crate::runtime) fn drain_weather_sync_result(&mut self) -> Option<WeatherSyncSnapshot> {
        let snap = {
            let mut map = weather_sync_registry()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let entry = map.get_mut(&self.id)?;
            let polled = entry.syncer.poll();
            if let Some(ref s) = polled {
                entry.last_summary = format_snapshot_summary(s);
            }
            polled
        };
        if let Some(ref s) = snap {
            self.apply_synced_weather(s.kind);
        }
        snap
    }

    /// 测试专用：清理当前实例在全局同步表中的槽位，避免跨用例串扰。
    #[cfg(test)]
    pub(in crate::runtime) fn reset_weather_sync_for_test(&self) {
        let mut map = weather_sync_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        map.remove(&self.id);
    }
}
