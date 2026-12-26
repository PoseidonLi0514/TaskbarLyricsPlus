//! 天气数据模型、Windows 原生定位、Open-Meteo 预报与城市搜索、本地缓存及后台刷新服务。
use crate::{
    config::{Config, home, now, write},
    net::{self, FetchOutcome},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

const REFRESH_SECS: u64 = 25 * 60;
const STALE_CACHE_SECS: u64 = 15 * 60;
const GEO_REUSE_KM: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherIconKind {
    Clear,
    MostlyClear,
    PartlyCloudy,
    Overcast,
    Fog,
    Drizzle,
    Rain,
    HeavyRain,
    FreezingRain,
    Snow,
    HeavySnow,
    Thunderstorm,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HourlyPoint {
    pub time_iso: String,
    pub label: String,
    pub temp: f32,
    pub weather_code: u8,
    pub is_day: bool,
    pub precip_prob: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WeatherSnapshot {
    pub city: String,
    pub region: String,
    pub country: String,
    pub is_current_location: bool,
    pub lat: f64,
    pub lon: f64,
    pub temp: f32,
    pub apparent_temp: f32,
    pub high: f32,
    pub low: f32,
    pub precip_prob: u8,
    pub humidity: u8,
    pub wind_speed: f32,
    pub weather_code: u8,
    pub is_day: bool,
    pub updated_at: u64,
    pub updated_hm: String,
    pub hourly: Vec<HourlyPoint>,
}

impl WeatherSnapshot {
    pub fn condition(&self) -> &'static str {
        wmo_text(self.weather_code)
    }

    pub fn display_city(&self) -> &str {
        if self.city.trim().is_empty() {
            "当前位置"
        } else {
            self.city.trim()
        }
    }

    pub fn subtitle(&self) -> String {
        let prefix = if self.is_current_location {
            "当前位置"
        } else {
            "已选城市"
        };
        if self.updated_hm.is_empty() {
            prefix.into()
        } else {
            format!("{prefix}，更新于 {}", self.updated_hm)
        }
    }

    pub fn hourly_range(&self) -> Option<(f32, f32)> {
        let mut iter = self.hourly.iter().map(|h| h.temp);
        let first = iter.next()?;
        let (mut lo, mut hi) = (first, first);
        for t in iter {
            lo = lo.min(t);
            hi = hi.max(t);
        }
        Some((lo, hi))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CityCandidate {
    pub name: String,
    pub admin1: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

impl CityCandidate {
    pub fn display_label(&self) -> String {
        let mut parts = vec![self.name.as_str()];
        if !self.admin1.is_empty() && self.admin1 != self.name {
            parts.push(self.admin1.as_str());
        }
        if !self.country.is_empty() {
            parts.push(self.country.as_str());
        }
        parts.join(" · ")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum WeatherStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    LocationDenied,
    NeedCity,
    Error(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeatherState {
    pub snapshot: Option<WeatherSnapshot>,
    pub status: WeatherStatus,
    pub rev: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct GeoCache {
    lat: f64,
    lon: f64,
    city: String,
    region: String,
    country: String,
    updated_at: u64,
}

pub fn round_temp(temp: f32) -> i32 {
    let v = temp.round() as i32;
    if v == 0 { 0 } else { v }
}

pub fn format_temp(temp: f32) -> String {
    format!("{}°", round_temp(temp))
}

pub fn wmo_text(code: u8) -> &'static str {
    match code {
        0 => "晴",
        1 => "大部晴朗",
        2 => "局部多云",
        3 => "阴",
        45 | 48 => "雾",
        51 | 53 | 55 => "毛毛雨",
        56 | 57 => "冻毛毛雨",
        61 => "小雨",
        63 => "中雨",
        65 => "大雨",
        66 | 67 => "冻雨",
        71 => "小雪",
        73 => "中雪",
        75 => "大雪",
        77 => "米雪",
        80 | 81 => "阵雨",
        82 => "强阵雨",
        85 | 86 => "阵雪",
        95 => "雷阵雨",
        96 | 99 => "雷暴冰雹",
        _ => "多云",
    }
}

pub fn wmo_kind(code: u8) -> WeatherIconKind {
    match code {
        0 => WeatherIconKind::Clear,
        1 => WeatherIconKind::MostlyClear,
        2 => WeatherIconKind::PartlyCloudy,
        3 => WeatherIconKind::Overcast,
        45 | 48 => WeatherIconKind::Fog,
        51 | 53 | 55 => WeatherIconKind::Drizzle,
        56 | 57 | 66 | 67 => WeatherIconKind::FreezingRain,
        61 | 63 | 80 | 81 => WeatherIconKind::Rain,
        65 | 82 => WeatherIconKind::HeavyRain,
        71 | 73 | 77 | 85 | 86 => WeatherIconKind::Snow,
        75 => WeatherIconKind::HeavySnow,
        95 | 96 | 99 => WeatherIconKind::Thunderstorm,
        _ => WeatherIconKind::PartlyCloudy,
    }
}

fn local_hm() -> String {
    unsafe {
        use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
        let mut st = SYSTEMTIME::default();
        GetLocalTime(&mut st);
        format!("{:02}:{:02}", st.wHour, st.wMinute)
    }
}

fn hour_label_from_iso(iso: &str, index: usize) -> String {
    if index == 0 {
        return "现在".into();
    }
    let Some((_, time)) = iso.split_once('T') else {
        return String::new();
    };
    let mut parts = time.split(':');
    let hour = parts
        .next()
        .and_then(|h| h.parse::<u32>().ok())
        .unwrap_or(0);
    let min = parts.next().unwrap_or("00");
    format!("{hour}:{min}")
}

fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = 6371.0_f64;
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let a = (dlat * 0.5).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlon * 0.5).sin().powi(2);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).max(0.0).sqrt());
    r * c
}

fn cache_path() -> std::path::PathBuf {
    home().join("weather-cache.json")
}

fn geo_cache_path() -> std::path::PathBuf {
    home().join("weather-geo.json")
}

pub fn load_cached() -> Option<WeatherSnapshot> {
    let bytes = fs::read(cache_path()).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn save_cached(snap: &WeatherSnapshot) {
    if let Ok(bytes) = serde_json::to_vec_pretty(snap) {
        let _ = write(&cache_path(), &bytes);
    }
}

fn load_geo_cache() -> Option<GeoCache> {
    let bytes = fs::read(geo_cache_path()).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn save_geo_cache(geo: &GeoCache) {
    if let Ok(bytes) = serde_json::to_vec_pretty(geo) {
        let _ = write(&geo_cache_path(), &bytes);
    }
}

enum DeviceLocation {
    Found {
        lat: f64,
        lon: f64,
        civic_city: String,
        civic_region: String,
        civic_country: String,
    },
    Denied,
    Unavailable,
}

fn resolve_device_location() -> DeviceLocation {
    use windows::{
        Devices::Geolocation::{GeolocationAccessStatus, Geolocator, PositionAccuracy},
        Foundation::TimeSpan,
    };
    // 非打包 Win32 应用在后台 MTA 线程调用 RequestAccessAsync 时可能返回 Unspecified，
    // 仅在明确 Denied 时中止，其余继续尝试直接拉取定位。
    if let Ok(GeolocationAccessStatus::Denied) =
        Geolocator::RequestAccessAsync().and_then(|op| op.join())
    {
        return DeviceLocation::Denied;
    }
    let Ok(geo) = Geolocator::new() else {
        return DeviceLocation::Unavailable;
    };
    let _ = geo.SetDesiredAccuracy(PositionAccuracy::High);
    let _ = geo.SetMovementThreshold(1000.0);
    // 与 WidBar 相同的缓存有效期与超时：maximumAge = 45 分钟，timeout = 12 秒。
    let max_age = TimeSpan {
        Duration: 45 * 60 * 10_000_000,
    };
    let timeout = TimeSpan {
        Duration: 12 * 10_000_000,
    };
    let gp = match geo
        .GetGeopositionAsyncWithAgeAndTimeout(max_age, timeout)
        .and_then(|op| op.join())
    {
        Ok(gp) => gp,
        Err(e) if e.code().0 == 0x80070005u32 as i32 => return DeviceLocation::Denied,
        Err(_) => return DeviceLocation::Unavailable,
    };
    let Ok(pos) = gp
        .Coordinate()
        .and_then(|c| c.Point())
        .and_then(|p| p.Position())
    else {
        return DeviceLocation::Unavailable;
    };
    let (mut civic_city, mut civic_region, mut civic_country) =
        (String::new(), String::new(), String::new());
    if let Ok(civic) = gp.CivicAddress() {
        civic_city = civic
            .City()
            .map(|s| s.to_string_lossy().trim().to_owned())
            .unwrap_or_default();
        civic_region = civic
            .State()
            .map(|s| s.to_string_lossy().trim().to_owned())
            .unwrap_or_default();
        civic_country = civic
            .Country()
            .map(|s| s.to_string_lossy().trim().to_owned())
            .unwrap_or_default();
    }
    DeviceLocation::Found {
        lat: pos.Latitude,
        lon: pos.Longitude,
        civic_city,
        civic_region,
        civic_country,
    }
}

pub fn reverse_geocode(lat: f64, lon: f64) -> Option<(String, String, String)> {
    let url = format!(
        "https://api.bigdatacloud.net/data/reverse-geocode-client?latitude={lat:.6}&longitude={lon:.6}&localityLanguage=zh"
    );
    let FetchOutcome::Ok(bytes) = net::get_outcome(&url) else {
        return None;
    };
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    let city = v
        .get("city")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            v.get("locality")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("")
        .to_owned();
    let region = v
        .get("principalSubdivision")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    let country = v
        .get("countryName")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    if city.is_empty() && region.is_empty() {
        return None;
    }
    Some((
        if city.is_empty() {
            region.clone()
        } else {
            city
        },
        region,
        country,
    ))
}

pub fn search_cities(query: &str) -> Vec<CityCandidate> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=8&language=zh&format=json",
        net::escape(q)
    );
    let FetchOutcome::Ok(bytes) = net::get_outcome(&url) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
        return Vec::new();
    };
    let Some(list) = v.get("results").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.trim().to_owned();
            let lat = item.get("latitude")?.as_f64()?;
            let lon = item.get("longitude")?.as_f64()?;
            if name.is_empty() {
                return None;
            }
            let admin1 = item
                .get("admin1")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_owned();
            let country = item
                .get("country")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_owned();
            Some(CityCandidate {
                name,
                admin1,
                country,
                lat,
                lon,
            })
        })
        .collect()
}

pub enum ForecastResult {
    Ok(WeatherSnapshot),
    RateLimited(u64),
    Err,
}

pub fn fetch_forecast(
    lat: f64,
    lon: f64,
    city: &str,
    region: &str,
    country: &str,
    is_current_location: bool,
) -> ForecastResult {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,precipitation,weather_code,wind_speed_10m&hourly=temperature_2m,weather_code,precipitation_probability,is_day&daily=temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_hours=24&forecast_days=1"
    );
    match net::get_outcome(&url) {
        FetchOutcome::Ok(bytes) => {
            match parse_open_meteo(&bytes, lat, lon, city, region, country, is_current_location) {
                Some(snap) => ForecastResult::Ok(snap),
                None => ForecastResult::Err,
            }
        }
        FetchOutcome::RateLimited(secs) => ForecastResult::RateLimited(secs),
        FetchOutcome::Err => ForecastResult::Err,
    }
}

fn parse_open_meteo(
    bytes: &[u8],
    lat: f64,
    lon: f64,
    city: &str,
    region: &str,
    country: &str,
    is_current_location: bool,
) -> Option<WeatherSnapshot> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let cur = v.get("current")?;
    let temp = cur.get("temperature_2m")?.as_f64()? as f32;
    let apparent_temp = cur
        .get("apparent_temperature")
        .and_then(Value::as_f64)
        .map(|x| x as f32)
        .unwrap_or(temp);
    let humidity = cur
        .get("relative_humidity_2m")
        .and_then(Value::as_f64)
        .map(|x| x.round().clamp(0.0, 100.0) as u8)
        .unwrap_or(0);
    let wind_speed = cur
        .get("wind_speed_10m")
        .and_then(Value::as_f64)
        .map(|x| x as f32)
        .unwrap_or(0.0);
    let weather_code = cur
        .get("weather_code")
        .and_then(Value::as_u64)
        .map(|x| x.min(255) as u8)
        .unwrap_or(0);
    let is_day = cur
        .get("is_day")
        .and_then(Value::as_u64)
        .map(|x| x != 0)
        .unwrap_or(true);

    let mut hourly = Vec::new();
    if let Some(h) = v.get("hourly") {
        let times = h.get("time").and_then(Value::as_array);
        let temps = h.get("temperature_2m").and_then(Value::as_array);
        let codes = h.get("weather_code").and_then(Value::as_array);
        let probs = h.get("precipitation_probability").and_then(Value::as_array);
        let days = h.get("is_day").and_then(Value::as_array);
        if let (Some(times), Some(temps)) = (times, temps) {
            let count = times.len().min(temps.len()).min(24);
            for i in 0..count {
                let Some(t_iso) = times[i].as_str() else {
                    continue;
                };
                let Some(t_val) = temps[i].as_f64() else {
                    continue;
                };
                let code = codes
                    .and_then(|a| a.get(i))
                    .and_then(Value::as_u64)
                    .map(|x| x.min(255) as u8)
                    .unwrap_or(weather_code);
                let prob = probs
                    .and_then(|a| a.get(i))
                    .and_then(Value::as_f64)
                    .map(|x| x.round().clamp(0.0, 100.0) as u8)
                    .unwrap_or(0);
                let day = days
                    .and_then(|a| a.get(i))
                    .and_then(Value::as_u64)
                    .map(|x| x != 0)
                    .unwrap_or(is_day);
                hourly.push(HourlyPoint {
                    time_iso: t_iso.to_owned(),
                    label: hour_label_from_iso(t_iso, i),
                    temp: t_val as f32,
                    weather_code: code,
                    is_day: day,
                    precip_prob: prob,
                });
            }
        }
    }

    let daily = v.get("daily");
    let high = daily
        .and_then(|d| d.get("temperature_2m_max"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_f64)
        .map(|x| x as f32)
        .unwrap_or_else(|| hourly.iter().map(|p| p.temp).fold(temp, f32::max));
    let low = daily
        .and_then(|d| d.get("temperature_2m_min"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_f64)
        .map(|x| x as f32)
        .unwrap_or_else(|| hourly.iter().map(|p| p.temp).fold(temp, f32::min));
    let precip_prob = hourly
        .first()
        .map(|p| p.precip_prob)
        .or_else(|| {
            daily
                .and_then(|d| d.get("precipitation_probability_max"))
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_f64)
                .map(|x| x.round().clamp(0.0, 100.0) as u8)
        })
        .unwrap_or(0);

    Some(WeatherSnapshot {
        city: city.trim().to_owned(),
        region: region.trim().to_owned(),
        country: country.trim().to_owned(),
        is_current_location,
        lat,
        lon,
        temp,
        apparent_temp,
        high,
        low,
        precip_prob,
        humidity,
        wind_speed,
        weather_code,
        is_day,
        updated_at: now(),
        updated_hm: local_hm(),
        hourly,
    })
}

pub enum WeatherCmd {
    Refresh { force_geo: bool },
    Stop,
}

enum WorkerEvent {
    Status(WeatherStatus),
    Snapshot(WeatherSnapshot),
}

pub struct Service {
    tx: Sender<WeatherCmd>,
    rx: Receiver<WorkerEvent>,
    pub state: WeatherState,
}

impl Service {
    pub fn new(cfg: Config) -> Self {
        let initial = load_cached().filter(|s| cache_matches_config(s, &cfg));
        let (tx, cmd_rx) = mpsc::channel();
        let (ev_tx, rx) = mpsc::channel();
        let seed = initial.clone();
        let status = if initial.is_some() {
            WeatherStatus::Ready
        } else {
            WeatherStatus::Loading
        };
        let state = WeatherState {
            snapshot: initial,
            status,
            rev: 1,
        };
        thread::spawn(move || worker_loop(cfg, seed, cmd_rx, ev_tx));
        Self { tx, rx, state }
    }

    pub fn refresh(&self, force_geo: bool) {
        let _ = self.tx.send(WeatherCmd::Refresh { force_geo });
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                WorkerEvent::Status(status) => {
                    if self.state.status != status {
                        self.state.status = status;
                        self.state.rev += 1;
                        changed = true;
                    }
                }
                WorkerEvent::Snapshot(snap) => {
                    self.state.snapshot = Some(snap);
                    self.state.status = WeatherStatus::Ready;
                    self.state.rev += 1;
                    changed = true;
                }
            }
        }
        changed
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.tx.send(WeatherCmd::Stop);
    }
}

fn cache_matches_config(snap: &WeatherSnapshot, cfg: &Config) -> bool {
    if cfg.weather_location_mode == "manual" {
        if let (Some(lat), Some(lon)) = (cfg.weather_lat, cfg.weather_lon) {
            return !snap.is_current_location
                && haversine_km(snap.lat, snap.lon, lat, lon) < 1.0
                && (cfg.weather_city.trim().is_empty() || snap.city == cfg.weather_city.trim());
        }
        return false;
    }
    snap.is_current_location
}

fn worker_loop(
    cfg: Config,
    seed: Option<WeatherSnapshot>,
    cmd_rx: Receiver<WeatherCmd>,
    ev_tx: Sender<WorkerEvent>,
) {
    unsafe {
        let _ = windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        );
    }
    let mut cached_geo = load_geo_cache();
    let mut fail_streak = 0u32;
    let mut retry_after_until: Option<Instant> = None;

    let initial_fresh = seed
        .as_ref()
        .is_some_and(|s| now().saturating_sub(s.updated_at) < STALE_CACHE_SECS);
    let mut next_refresh = if initial_fresh {
        Instant::now() + Duration::from_secs(REFRESH_SECS)
    } else {
        Instant::now()
    };

    loop {
        let wait = next_refresh.saturating_duration_since(Instant::now());
        let mut force_geo = false;
        match cmd_rx.recv_timeout(wait) {
            Ok(WeatherCmd::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(WeatherCmd::Refresh { force_geo: fg }) => {
                force_geo = fg;
                // 合并队列中重复的刷新指令（SharedRequests 思想）。
                while let Ok(extra) = cmd_rx.try_recv() {
                    match extra {
                        WeatherCmd::Stop => return,
                        WeatherCmd::Refresh { force_geo: more } => force_geo |= more,
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if let Some(until) = retry_after_until
            && Instant::now() < until
        {
            next_refresh = until;
            continue;
        }
        let _ = ev_tx.send(WorkerEvent::Status(WeatherStatus::Loading));

        let target = if cfg.weather_location_mode == "manual" {
            if let (Some(lat), Some(lon)) = (cfg.weather_lat, cfg.weather_lon) {
                let city = if cfg.weather_city.trim().is_empty() {
                    "已选城市".to_owned()
                } else {
                    cfg.weather_city.trim().to_owned()
                };
                Ok((lat, lon, city, String::new(), String::new(), false))
            } else {
                Err(WeatherStatus::NeedCity)
            }
        } else {
            let need_geo = force_geo
                || cached_geo.is_none()
                || cached_geo
                    .as_ref()
                    .is_some_and(|g| now().saturating_sub(g.updated_at) >= 45 * 60);
            if need_geo {
                match resolve_device_location() {
                    DeviceLocation::Found {
                        lat,
                        lon,
                        civic_city,
                        civic_region,
                        civic_country,
                    } => {
                        let (city, region, country) = if !civic_city.is_empty() {
                            (civic_city, civic_region, civic_country)
                        } else if let Some(prev) = cached_geo.as_ref().filter(|g| {
                            !g.city.is_empty()
                                && haversine_km(g.lat, g.lon, lat, lon) < GEO_REUSE_KM
                        }) {
                            (prev.city.clone(), prev.region.clone(), prev.country.clone())
                        } else if let Some((c, r, co)) = reverse_geocode(lat, lon) {
                            (c, r, co)
                        } else {
                            ("当前位置".into(), String::new(), String::new())
                        };
                        let geo = GeoCache {
                            lat,
                            lon,
                            city: city.clone(),
                            region: region.clone(),
                            country: country.clone(),
                            updated_at: now(),
                        };
                        save_geo_cache(&geo);
                        cached_geo = Some(geo);
                        Ok((lat, lon, city, region, country, true))
                    }
                    DeviceLocation::Denied => Err(WeatherStatus::LocationDenied),
                    DeviceLocation::Unavailable => {
                        if let Some(prev) = &cached_geo {
                            Ok((
                                prev.lat,
                                prev.lon,
                                prev.city.clone(),
                                prev.region.clone(),
                                prev.country.clone(),
                                true,
                            ))
                        } else {
                            Err(WeatherStatus::Error("无法获取当前位置".into()))
                        }
                    }
                }
            } else if let Some(prev) = &cached_geo {
                Ok((
                    prev.lat,
                    prev.lon,
                    prev.city.clone(),
                    prev.region.clone(),
                    prev.country.clone(),
                    true,
                ))
            } else {
                Err(WeatherStatus::Error("无法获取当前位置".into()))
            }
        };

        match target {
            Ok((lat, lon, city, region, country, is_current)) => {
                match fetch_forecast(lat, lon, &city, &region, &country, is_current) {
                    ForecastResult::Ok(snap) => {
                        fail_streak = 0;
                        retry_after_until = None;
                        save_cached(&snap);
                        let _ = ev_tx.send(WorkerEvent::Snapshot(snap));
                        next_refresh = Instant::now() + Duration::from_secs(REFRESH_SECS);
                    }
                    ForecastResult::RateLimited(secs) => {
                        let until = Instant::now() + Duration::from_secs(secs);
                        retry_after_until = Some(until);
                        let _ = ev_tx.send(WorkerEvent::Status(WeatherStatus::Error(
                            "请求频繁，稍后自动重试".into(),
                        )));
                        next_refresh = until;
                    }
                    ForecastResult::Err => {
                        fail_streak = (fail_streak + 1).min(4);
                        let backoff = match fail_streak {
                            1 => 60,
                            2 => 300,
                            _ => 900,
                        };
                        let _ = ev_tx.send(WorkerEvent::Status(WeatherStatus::Error(
                            "天气获取失败，稍后重试".into(),
                        )));
                        next_refresh = Instant::now() + Duration::from_secs(backoff);
                    }
                }
            }
            Err(status) => {
                let _ = ev_tx.send(WorkerEvent::Status(status));
                next_refresh = Instant::now() + Duration::from_secs(300);
            }
        }
    }
}

pub fn fixture_snapshot() -> WeatherSnapshot {
    let samples: [(&str, &str, f32, u8, bool, u8); 24] = [
        ("2026-12-26T17:00", "现在", 1.0, 0, true, 0),
        ("2026-12-26T18:00", "18:00", -1.2, 0, false, 0),
        ("2026-12-26T19:00", "19:00", -2.1, 0, false, 0),
        ("2026-12-26T20:00", "20:00", -2.8, 0, false, 0),
        ("2026-12-26T21:00", "21:00", -3.0, 0, false, 0),
        ("2026-12-26T22:00", "22:00", -2.7, 0, false, 0),
        ("2026-12-26T23:00", "23:00", -3.1, 0, false, 0),
        ("2026-12-27T00:00", "0:00", -3.4, 0, false, 0),
        ("2026-12-27T01:00", "1:00", -3.8, 0, false, 0),
        ("2026-12-27T02:00", "2:00", -4.1, 0, false, 0),
        ("2026-12-27T03:00", "3:00", -4.4, 0, false, 0),
        ("2026-12-27T04:00", "4:00", -4.6, 0, false, 0),
        ("2026-12-27T05:00", "5:00", -4.5, 0, false, 0),
        ("2026-12-27T06:00", "6:00", -5.0, 0, false, 0),
        ("2026-12-27T07:00", "7:00", -5.6, 0, false, 0),
        ("2026-12-27T08:00", "8:00", -6.0, 0, true, 0),
        ("2026-12-27T09:00", "9:00", -4.1, 0, true, 0),
        ("2026-12-27T10:00", "10:00", -2.0, 0, true, 0),
        ("2026-12-27T11:00", "11:00", -0.2, 0, true, 0),
        ("2026-12-27T12:00", "12:00", 1.5, 0, true, 0),
        ("2026-12-27T13:00", "13:00", 2.8, 0, true, 0),
        ("2026-12-27T14:00", "14:00", 3.4, 0, true, 0),
        ("2026-12-27T15:00", "15:00", 3.8, 1, true, 5),
        ("2026-12-27T16:00", "16:00", 3.2, 1, true, 5),
    ];
    let hourly = samples
        .into_iter()
        .map(
            |(iso, label, temp, weather_code, is_day, precip_prob)| HourlyPoint {
                time_iso: iso.into(),
                label: label.into(),
                temp,
                weather_code,
                is_day,
                precip_prob,
            },
        )
        .collect();
    WeatherSnapshot {
        city: "西安市".into(),
        region: "陕西省".into(),
        country: "中国".into(),
        is_current_location: true,
        lat: 34.26,
        lon: 108.94,
        temp: -1.1,
        apparent_temp: -4.8,
        high: 2.0,
        low: -5.0,
        precip_prob: 0,
        humidity: 55,
        wind_speed: 3.2,
        weather_code: 0,
        is_day: false,
        updated_at: 1_798_278_540,
        updated_hm: "17:49".into(),
        hourly,
    }
}

pub fn fixture_response(url: &str) -> Option<Vec<u8>> {
    use serde_json::json;
    if url.contains("api.bigdatacloud.net/data/reverse-geocode-client") {
        let v = json!({
            "city": "西安市",
            "locality": "莲湖区",
            "principalSubdivision": "陕西省",
            "countryName": "中国"
        });
        return Some(v.to_string().into_bytes());
    }
    if url.contains("geocoding-api.open-meteo.com/v1/search") {
        let v = json!({
            "results": [
                {
                    "name": "西安",
                    "admin1": "陕西",
                    "country": "中国",
                    "latitude": 34.25833,
                    "longitude": 108.92861
                }
            ]
        });
        return Some(v.to_string().into_bytes());
    }
    if url.contains("api.open-meteo.com/v1/forecast") {
        let snap = fixture_snapshot();
        let times: Vec<_> = snap.hourly.iter().map(|h| h.time_iso.as_str()).collect();
        let temps: Vec<_> = snap.hourly.iter().map(|h| h.temp).collect();
        let codes: Vec<_> = snap.hourly.iter().map(|h| h.weather_code).collect();
        let probs: Vec<_> = snap.hourly.iter().map(|h| h.precip_prob).collect();
        let days: Vec<_> = snap.hourly.iter().map(|h| u8::from(h.is_day)).collect();
        let v = json!({
            "current": {
                "temperature_2m": snap.temp,
                "apparent_temperature": snap.apparent_temp,
                "relative_humidity_2m": snap.humidity,
                "weather_code": snap.weather_code,
                "is_day": u8::from(snap.is_day),
                "wind_speed_10m": snap.wind_speed
            },
            "daily": {
                "temperature_2m_max": [snap.high],
                "temperature_2m_min": [snap.low],
                "precipitation_probability_max": [snap.precip_prob]
            },
            "hourly": {
                "time": times,
                "temperature_2m": temps,
                "weather_code": codes,
                "precipitation_probability": probs,
                "is_day": days
            }
        });
        return Some(v.to_string().into_bytes());
    }
    None
}

pub fn check() {
    assert_eq!(format_temp(-0.2), "0°");
    assert_eq!(format_temp(-1.1), "-1°");
    assert_eq!(format_temp(3.6), "4°");
    assert_eq!(wmo_text(0), "晴");
    assert_eq!(wmo_text(63), "中雨");
    assert_eq!(wmo_text(95), "雷阵雨");
    assert_eq!(hour_label_from_iso("2026-12-26T17:00", 0), "现在");
    assert_eq!(hour_label_from_iso("2026-12-27T02:00", 9), "2:00");
    assert_eq!(hour_label_from_iso("2026-12-26T20:00", 3), "20:00");
    assert!(haversine_km(34.26, 108.94, 34.26, 108.94) < 0.001);
    assert!(haversine_km(34.26, 108.94, 39.90, 116.40) > 800.0);

    net::FIXTURES.store(true, std::sync::atomic::Ordering::Relaxed);
    let rev = reverse_geocode(34.26, 108.94).expect("fixture reverse geocode");
    assert_eq!(rev.0, "西安市");
    let found = search_cities("西安");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "西安");
    let ForecastResult::Ok(snap) = fetch_forecast(34.26, 108.94, "西安市", "陕西", "中国", true)
    else {
        panic!("fixture forecast failed");
    };
    assert_eq!(snap.city, "西安市");
    assert_eq!(snap.hourly.len(), 24);
    assert_eq!(snap.hourly[0].label, "现在");
    assert_eq!(snap.hourly[9].label, "2:00");
    assert!(!snap.is_day);
    assert_eq!(format_temp(snap.temp), "-1°");
    net::FIXTURES.store(false, std::sync::atomic::Ordering::Relaxed);
}
