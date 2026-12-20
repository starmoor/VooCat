//! `ID-84` 实时天气同步：WMO 天气码到 `WeatherKind` 纯映射、Open-Meteo JSON 轻量解析与 30 分钟冷却静默后台拉取器。

use std::{
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use whisker_core::event::WeatherKind;

/// 默认天气同步冷却时长（30 分钟）。
pub const WEATHER_SYNC_COOLDOWN: Duration = Duration::from_secs(30 * 60);
/// 单次天气 HTTP 响应正文上限（256 KiB），避免异常响应占满内存。
const MAX_RESPONSE_BYTES: usize = 256 * 1024;
/// Open-Meteo 地理编码接口地址。
const GEOCODING_ENDPOINT: &str = "https://geocoding-api.open-meteo.com/v1/search";
/// Open-Meteo 实时天气接口地址。
const FORECAST_ENDPOINT: &str = "https://api.open-meteo.com/v1/forecast";
/// 大风直接映射为落叶/微风氛围的风速阈值（km/h）。
pub const WIND_LEAVES_STRONG_KMH: f32 = 24.0;
/// 多云/阴雾叠加轻风映射为落叶氛围的风速阈值（km/h）。
pub const WIND_LEAVES_CLOUDY_KMH: f32 = 16.0;

/// 地理编码解析得到的城市与经纬度。
#[derive(Debug, Clone, PartialEq)]
pub struct GeoLocation {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// 从 Open-Meteo 响应解析出的当前天气原始字段。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpenMeteoCurrent {
    pub weather_code: u16,
    pub is_day: bool,
    pub wind_speed_kmh: f32,
    pub temperature_c: Option<f32>,
}

/// 后台拉取完成后的最终天气快照（供运行时直接映射并驱动 `Event::Weather`）。
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherSyncSnapshot {
    pub kind: WeatherKind,
    pub wmo_code: u16,
    pub is_day: bool,
    pub wind_kmh: f32,
    pub temperature_c: Option<f32>,
    pub location_label: String,
}

/// 天气查询目标：支持城市名（先地理编码）或直接指定经纬度。
#[derive(Debug, Clone, PartialEq)]
pub enum WeatherQuery {
    City(String),
    Coords { lat: f64, lon: f64, label: String },
}

/// 将 WMO 天气代码、昼夜标记与风速（km/h）映射为桌面微天气 `WeatherKind`。
///
/// 映射优先级：
/// 1. 降水/雷雨（`51..=57`、`61..=67`、`80..=82`、`95..=99`）→ `Rain`；
/// 2. 降雪/雪粒/阵雪（`71..=77`、`85..=86`）→ `Snow`；
/// 3. 大风（`>= 24 km/h`）或多云/阴雾微风（`2..=3 | 45 | 48` 且 `>= 16 km/h`）→ `Leaves`；
/// 4. 白天晴朗/少云（`0..=1` 且 `is_day`）→ `Sunbeam`；
/// 5. 夜晚晴朗或其余平静天气 → `Clear`。
pub fn map_wmo_code_to_weather(wmo_code: u16, is_day: bool, wind_kmh: f32) -> WeatherKind {
    let wind = if wind_kmh.is_finite() {
        wind_kmh.max(0.0)
    } else {
        0.0
    };
    match wmo_code {
        51..=57 | 61..=67 | 80..=82 | 95..=99 => WeatherKind::Rain,
        71..=77 | 85..=86 => WeatherKind::Snow,
        _ if wind >= WIND_LEAVES_STRONG_KMH => WeatherKind::Leaves,
        2..=3 | 45 | 48 if wind >= WIND_LEAVES_CLOUDY_KMH => WeatherKind::Leaves,
        0..=1 if is_day => WeatherKind::Sunbeam,
        _ => WeatherKind::Clear,
    }
}

/// 对 URL 查询值做最小 UTF-8 百分号编码（保留 RFC 3986 非保留字符）。
fn percent_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        let keep = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if keep {
            out.push(*byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0F) as usize] as char);
        }
    }
    out
}

/// 构造 Open-Meteo 城市地理编码查询 URL；空字符串或过长输入返回 `None`。
pub fn build_geocoding_url(city: &str) -> Option<String> {
    let trimmed = city.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 80 {
        return None;
    }
    let encoded = percent_encode(trimmed);
    Some(format!(
        "{GEOCODING_ENDPOINT}?name={encoded}&count=1&language=zh&format=json"
    ))
}

/// 构造 Open-Meteo 实时天气查询 URL；非法经纬度返回 `None`。
pub fn build_forecast_url(lat: f64, lon: f64) -> Option<String> {
    if !lat.is_finite()
        || !lon.is_finite()
        || !(-90.0..=90.0).contains(&lat)
        || !(-180.0..=180.0).contains(&lon)
    {
        return None;
    }
    Some(format!(
        "{FORECAST_ENDPOINT}?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,is_day,weather_code,wind_speed_10m&timezone=auto"
    ))
}

/// 轻量解析 Open-Meteo 地理编码 JSON，提取首条合法结果。
pub fn parse_geocoding_json(raw: &str) -> Option<GeoLocation> {
    let root: Value = serde_json::from_str(raw).ok()?;
    let first = root.get("results")?.as_array()?.first()?;
    let lat = first.get("latitude")?.as_f64()?;
    let lon = first.get("longitude")?.as_f64()?;
    if !lat.is_finite()
        || !lon.is_finite()
        || !(-90.0..=90.0).contains(&lat)
        || !(-180.0..=180.0).contains(&lon)
    {
        return None;
    }
    let name = first
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("未知地点")
        .to_string();
    Some(GeoLocation {
        name,
        latitude: lat,
        longitude: lon,
    })
}

/// 轻量解析 Open-Meteo 实时天气 JSON（同时兼容新版 `current` 与旧版 `current_weather` 字段）。
pub fn parse_forecast_json(raw: &str) -> Option<OpenMeteoCurrent> {
    let root: Value = serde_json::from_str(raw).ok()?;
    let (block, code_key, wind_key, temp_key) = if let Some(cur) = root.get("current") {
        (cur, "weather_code", "wind_speed_10m", "temperature_2m")
    } else if let Some(legacy) = root.get("current_weather") {
        (legacy, "weathercode", "windspeed", "temperature")
    } else {
        return None;
    };

    let code_u64 = block.get(code_key)?.as_u64()?;
    let weather_code = u16::try_from(code_u64).ok()?;
    let is_day = match block.get("is_day") {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().is_some_and(|v| v != 0),
        _ => true,
    };
    let wind_speed_kmh = block
        .get(wind_key)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v as f32)
        .unwrap_or(0.0);
    let temperature_c = block
        .get(temp_key)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map(|v| v as f32);

    Some(OpenMeteoCurrent {
        weather_code,
        is_day,
        wind_speed_kmh,
        temperature_c,
    })
}

/// 使用外部注入的抓取函数执行一次完整天气拉取（支持离线单测，任何异常均静默返回 `None`）。
pub fn fetch_weather_with<F>(query: &WeatherQuery, mut fetcher: F) -> Option<WeatherSyncSnapshot>
where
    F: FnMut(&str) -> Option<String>,
{
    let (lat, lon, label) = match query {
        WeatherQuery::City(city) => {
            let geo_url = build_geocoding_url(city)?;
            let geo_body = fetcher(&geo_url)?;
            let geo = parse_geocoding_json(&geo_body)?;
            (geo.latitude, geo.longitude, geo.name)
        }
        WeatherQuery::Coords { lat, lon, label } => {
            if !lat.is_finite()
                || !lon.is_finite()
                || !(-90.0..=90.0).contains(lat)
                || !(-180.0..=180.0).contains(lon)
            {
                return None;
            }
            let clean_label = if label.trim().is_empty() {
                format!("{lat:.2},{lon:.2}")
            } else {
                label.trim().to_string()
            };
            (*lat, *lon, clean_label)
        }
    };

    let forecast_url = build_forecast_url(lat, lon)?;
    let forecast_body = fetcher(&forecast_url)?;
    let cur = parse_forecast_json(&forecast_body)?;
    let kind = map_wmo_code_to_weather(cur.weather_code, cur.is_day, cur.wind_speed_kmh);
    Some(WeatherSyncSnapshot {
        kind,
        wmo_code: cur.weather_code,
        is_day: cur.is_day,
        wind_kmh: cur.wind_speed_kmh,
        temperature_c: cur.temperature_c,
        location_label: label,
    })
}

/// 通过系统自带 `curl` 执行带超时的只读 HTTPS GET（零新增外部 crate，失败或超时一律静默返回 `None`）。
fn http_get_text(url: &str) -> Option<String> {
    let mut cmd = Command::new("curl");
    cmd.args([
        "--silent",
        "--show-error",
        "--fail",
        "--location",
        "--connect-timeout",
        "4",
        "--max-time",
        "6",
        url,
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd.output().ok()?;
    if !output.status.success()
        || output.stdout.is_empty()
        || output.stdout.len() > MAX_RESPONSE_BYTES
    {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

/// 非阻塞后台天气同步器：默认 30 分钟冷却、单飞防重入，断网/超时/畸形响应静默忽略。
pub struct WeatherSyncer {
    cooldown: Duration,
    last_attempt: Option<Instant>,
    inflight: Option<Receiver<Option<WeatherSyncSnapshot>>>,
    last_snapshot: Option<WeatherSyncSnapshot>,
}

impl Default for WeatherSyncer {
    fn default() -> Self {
        Self::new(WEATHER_SYNC_COOLDOWN)
    }
}

impl WeatherSyncer {
    /// 创建带指定冷却时长的后台天气同步器。
    pub fn new(cooldown: Duration) -> Self {
        Self {
            cooldown,
            last_attempt: None,
            inflight: None,
            last_snapshot: None,
        }
    }

    /// 返回最近一次成功拉取并缓存的天气快照。
    pub fn last_snapshot(&self) -> Option<&WeatherSyncSnapshot> {
        self.last_snapshot.as_ref()
    }

    /// 检查当前是否满足冷却且无在途请求。
    pub fn can_trigger(&self, now: Instant) -> bool {
        if self.inflight.is_some() {
            return false;
        }
        match self.last_attempt {
            None => true,
            Some(prev) => now.saturating_duration_since(prev) >= self.cooldown,
        }
    }

    /// 冷却到期时拉起一次独立后台线程静默同步（立即返回，不阻塞主循环）。
    pub fn maybe_trigger(&mut self, query: &WeatherQuery, now: Instant) -> bool {
        self.maybe_trigger_with(query, now, http_get_text)
    }

    /// 可注入自定义抓取器的后台触发入口（供离线单测验证冷却与异步投递）。
    pub fn maybe_trigger_with<F>(&mut self, query: &WeatherQuery, now: Instant, fetcher: F) -> bool
    where
        F: FnMut(&str) -> Option<String> + Send + 'static,
    {
        if !self.can_trigger(now) {
            return false;
        }
        self.last_attempt = Some(now);
        let owned_query = query.clone();
        let (tx, rx) = mpsc::channel();
        self.inflight = Some(rx);
        let _ = thread::Builder::new()
            .name("voocat-weather-sync".into())
            .spawn(move || {
                let res = fetch_weather_with(&owned_query, fetcher);
                let _ = tx.send(res);
            });
        true
    }

    /// 非阻塞轮询后台线程结果；拿到新快照时更新内部缓存并返回 `Some(snapshot)`。
    pub fn poll(&mut self) -> Option<WeatherSyncSnapshot> {
        let rx = self.inflight.as_ref()?;
        match rx.try_recv() {
            Ok(Some(snap)) => {
                self.inflight = None;
                self.last_snapshot = Some(snap.clone());
                Some(snap)
            }
            Ok(None) | Err(TryRecvError::Disconnected) => {
                self.inflight = None;
                None
            }
            Err(TryRecvError::Empty) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wmo_code_maps_all_ranges_day_night_and_wind_correctly() {
        // 晴朗白天 -> Sunbeam，夜晚 -> Clear
        assert_eq!(map_wmo_code_to_weather(0, true, 5.0), WeatherKind::Sunbeam);
        assert_eq!(map_wmo_code_to_weather(1, true, 12.0), WeatherKind::Sunbeam);
        assert_eq!(map_wmo_code_to_weather(0, false, 5.0), WeatherKind::Clear);
        assert_eq!(map_wmo_code_to_weather(1, false, 10.0), WeatherKind::Clear);

        // 雨/毛毛雨/阵雨/雷雨 -> Rain（不受昼夜与风速影响）
        for code in [51, 55, 57, 61, 63, 65, 67, 80, 82, 95, 96, 99] {
            assert_eq!(
                map_wmo_code_to_weather(code, true, 30.0),
                WeatherKind::Rain,
                "WMO {code} 应映射为 Rain"
            );
            assert_eq!(
                map_wmo_code_to_weather(code, false, 0.0),
                WeatherKind::Rain,
                "夜晚 WMO {code} 应映射为 Rain"
            );
        }

        // 雪/雪粒/阵雪 -> Snow
        for code in [71, 73, 75, 77, 85, 86] {
            assert_eq!(
                map_wmo_code_to_weather(code, true, 28.0),
                WeatherKind::Snow,
                "WMO {code} 应映射为 Snow"
            );
        }

        // 大风或阴云微风 -> Leaves
        assert_eq!(
            map_wmo_code_to_weather(0, true, WIND_LEAVES_STRONG_KMH),
            WeatherKind::Leaves
        );
        assert_eq!(
            map_wmo_code_to_weather(3, true, WIND_LEAVES_CLOUDY_KMH),
            WeatherKind::Leaves
        );
        assert_eq!(
            map_wmo_code_to_weather(45, false, WIND_LEAVES_CLOUDY_KMH + 2.0),
            WeatherKind::Leaves
        );

        // 平静阴天/雾/异常风速 NaN -> Clear
        assert_eq!(map_wmo_code_to_weather(3, true, 8.0), WeatherKind::Clear);
        assert_eq!(
            map_wmo_code_to_weather(0, true, f32::NAN),
            WeatherKind::Sunbeam
        );
        assert_eq!(
            map_wmo_code_to_weather(48, false, f32::INFINITY),
            WeatherKind::Clear
        );
        assert_eq!(map_wmo_code_to_weather(999, true, 0.0), WeatherKind::Clear);
    }

    #[test]
    fn parses_open_meteo_geocoding_forecast_and_tolerates_malformed_json() {
        let geo_raw = r#"{"results":[{"name":"上海","latitude":31.2304,"longitude":121.4737}]}"#;
        let geo = parse_geocoding_json(geo_raw).expect("应解析合法地理编码 JSON");
        assert_eq!(geo.name, "上海");
        assert!((geo.latitude - 31.2304).abs() < 1e-4);

        let cur_raw = r#"{"current":{"temperature_2m":22.5,"is_day":1,"weather_code":63,"wind_speed_10m":14.2}}"#;
        let cur = parse_forecast_json(cur_raw).expect("应解析新版 current JSON");
        assert_eq!(cur.weather_code, 63);
        assert!(cur.is_day);
        assert!((cur.wind_speed_kmh - 14.2).abs() < 1e-3);
        assert_eq!(cur.temperature_c, Some(22.5));

        // 兼容旧版 current_weather 格式
        let legacy_raw = r#"{"current_weather":{"temperature":1.0,"is_day":0,"weathercode":73,"windspeed":9.0}}"#;
        let legacy = parse_forecast_json(legacy_raw).expect("应兼容 legacy current_weather");
        assert_eq!(legacy.weather_code, 73);
        assert!(!legacy.is_day);

        // 畸形 JSON / 越界坐标 / 缺字段一律静默返回 None
        for bad in [
            "",
            "not-json",
            "{}",
            r#"{"results":[]}"#,
            r#"{"results":[{"latitude":120.0,"longitude":0.0}]}"#,
            r#"{"current":{"weather_code":"bad"}}"#,
        ] {
            assert!(parse_geocoding_json(bad).is_none());
            assert!(parse_forecast_json(bad).is_none());
        }
        assert!(build_geocoding_url("   ").is_none());
        assert!(build_forecast_url(95.0, 10.0).is_none());
        assert!(build_forecast_url(f64::NAN, 10.0).is_none());
    }

    #[test]
    fn fetch_weather_with_and_background_syncer_enforce_cooldown() {
        let query = WeatherQuery::City("Beijing".into());
        let snap = fetch_weather_with(&query, |url| {
            if url.contains("geocoding") {
                Some(r#"{"results":[{"name":"北京","latitude":39.9042,"longitude":116.4074}]}"#.into())
            } else {
                Some(r#"{"current":{"temperature_2m":18.0,"is_day":1,"weather_code":0,"wind_speed_10m":6.0}}"#.into())
            }
        })
        .expect("离线模拟抓取应返回 Sunbeam 快照");
        assert_eq!(snap.kind, WeatherKind::Sunbeam);
        assert_eq!(snap.location_label, "北京");

        // 断网模拟（返回 None）绝不 panic
        assert!(fetch_weather_with(&query, |_| None).is_none());

        // 同步器冷却与非阻塞轮询
        let mut syncer = WeatherSyncer::new(Duration::from_secs(1_800));
        let t0 = Instant::now();
        let coords = WeatherQuery::Coords {
            lat: 31.23,
            lon: 121.47,
            label: "上海".into(),
        };
        assert!(syncer.maybe_trigger_with(&coords, t0, |_| {
            Some(r#"{"current":{"temperature_2m":12.0,"is_day":1,"weather_code":61,"wind_speed_10m":10.0}}"#.into())
        }));
        // 冷却期内不能重复触发
        assert!(!syncer.maybe_trigger_with(&coords, t0 + Duration::from_secs(60), |_| None));

        // 等待后台线程完成并读取结果
        let mut got = None;
        for _ in 0..50 {
            if let Some(s) = syncer.poll() {
                got = Some(s);
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let got = got.expect("后台同步器应返回 Rain 快照");
        assert_eq!(got.kind, WeatherKind::Rain);
        assert_eq!(got.location_label, "上海");
        assert!(syncer.last_snapshot().is_some());
        // 冷却期内即使线程结束也不能重触，满 30 分钟后才可再次触发
        assert!(!syncer.can_trigger(t0 + Duration::from_secs(1_799)));
        assert!(syncer.can_trigger(t0 + Duration::from_secs(1_800)));
    }
}
