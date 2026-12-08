//! Optional Open-Meteo weather fetcher with strict disk caching in
//! `$XDG_CACHE_HOME/yokoso/weather.json`. Makes zero network requests unless
//! the `weather` bar module is enabled and the local cache is missing or stale.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One daily forecast summary from Open-Meteo.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ForecastDay {
    /// ISO date string (`YYYY-MM-DD`).
    pub date: String,
    /// WMO weather interpretation code.
    pub code: u8,
    pub min_c: f64,
    pub max_c: f64,
}

/// Cached current conditions and 4-day forecast.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Report {
    pub fetched: u64,
    pub lat: f64,
    pub lon: f64,
    pub temp_c: f64,
    pub feels_c: f64,
    pub humidity: u8,
    pub wind_kmh: f64,
    pub code: u8,
    pub is_day: bool,
    pub days: Vec<ForecastDay>,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Cache location: `$XDG_CACHE_HOME/yokoso/weather.json`.
pub fn cache_path() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("yokoso")
        .join("weather.json")
}

impl Report {
    /// Reads cached weather from `$XDG_CACHE_HOME/yokoso/weather.json`.
    pub fn load() -> Option<Self> {
        Self::load_from(&cache_path())
    }

    pub fn load_from(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Atomically saves the weather report to `path`.
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let body = serde_json::to_string(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.new");
        std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// Whether this report is fresh for `(lat, lon)` under `interval_mins` (min 10 min).
    pub fn is_fresh(&self, lat: f64, lon: f64, interval_mins: u32, now: u64) -> bool {
        let ttl = u64::from(interval_mins.max(10)) * 60;
        now.saturating_sub(self.fetched) < ttl && (self.lat - lat).abs() < 0.05 && (self.lon - lon).abs() < 0.05
    }
}

/// Formats temperature in Celsius or Fahrenheit (`18°` / `64°`).
pub fn format_temp(temp_c: f64, fahrenheit: bool) -> String {
    let val = if fahrenheit { temp_c * 9.0 / 5.0 + 32.0 } else { temp_c };
    format!("{:.0}\u{00b0}", val.round())
}

/// Built-in icon name for a WMO weather code.
pub fn icon(code: u8, is_day: bool) -> &'static str {
    match code {
        0 => {
            if is_day {
                "sun"
            } else {
                "moon"
            }
        }
        1..=3 | 45 | 48 => "cloud",
        51..=67 | 80..=82 => "cloud-rain",
        71..=77 | 85 | 86 => "cloud-snow",
        95..=99 => "cloud-bolt",
        _ => "cloud",
    }
}

/// Human-readable condition label for a WMO weather code.
pub fn describe(code: u8) -> &'static str {
    match code {
        0 => "Clear sky",
        1 => "Mainly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 | 80..=82 => "Rain",
        71..=77 | 85 | 86 => "Snow",
        95..=99 => "Thunderstorm",
        _ => "Cloudy",
    }
}

/// Parses an Open-Meteo JSON response into a `Report`.
pub fn parse_open_meteo(body: &str, lat: f64, lon: f64, now: u64) -> Option<Report> {
    let json: Value = serde_json::from_str(body).ok()?;
    let cur = json.get("current")?;
    let temp_c = cur.get("temperature_2m")?.as_f64()?;
    let feels_c = cur
        .get("apparent_temperature")
        .and_then(Value::as_f64)
        .unwrap_or(temp_c);
    let humidity = cur
        .get("relative_humidity_2m")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(100) as u8;
    let wind_kmh = cur.get("wind_speed_10m").and_then(Value::as_f64).unwrap_or(0.0);
    let code = cur.get("weather_code").and_then(Value::as_u64).unwrap_or(0).min(255) as u8;
    let is_day = cur.get("is_day").and_then(Value::as_u64).unwrap_or(1) != 0;

    let mut days = Vec::new();
    if let Some(daily) = json.get("daily")
        && let (Some(dates), Some(codes), Some(mins), Some(maxs)) = (
            daily.get("time").and_then(Value::as_array),
            daily.get("weather_code").and_then(Value::as_array),
            daily.get("temperature_2m_min").and_then(Value::as_array),
            daily.get("temperature_2m_max").and_then(Value::as_array),
        )
    {
        for i in 0..dates.len().min(codes.len()).min(mins.len()).min(maxs.len()).min(4) {
            if let (Some(date), Some(dc), Some(min_c), Some(max_c)) =
                (dates[i].as_str(), codes[i].as_u64(), mins[i].as_f64(), maxs[i].as_f64())
            {
                days.push(ForecastDay {
                    date: date.to_owned(),
                    code: dc.min(255) as u8,
                    min_c,
                    max_c,
                });
            }
        }
    }

    Some(Report {
        fetched: now,
        lat,
        lon,
        temp_c,
        feels_c,
        humidity,
        wind_kmh,
        code,
        is_day,
        days,
    })
}

/// Fetches fresh weather from Open-Meteo for `(lat, lon)` via `curl` and saves
/// it to `$XDG_CACHE_HOME/yokoso/weather.json`.
pub fn fetch(lat: f64, lon: f64) -> Option<Report> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=4&timezone=auto"
    );
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "8", &url])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let body = String::from_utf8(out.stdout).ok()?;
    let report = parse_open_meteo(&body, lat, lon, now_secs())?;
    if let Err(error) = report.save_to(&cache_path()) {
        tracing::warn!(%error, "weather cache not saved");
    }
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_open_meteo_response_and_caches_with_coord_check() {
        let sample = r#"{
            "current": {
                "temperature_2m": 18.4,
                "apparent_temperature": 17.1,
                "relative_humidity_2m": 62,
                "weather_code": 61,
                "wind_speed_10m": 12.6,
                "is_day": 1
            },
            "daily": {
                "time": ["2026-12-08", "2026-12-09"],
                "weather_code": [61, 0],
                "temperature_2m_min": [11.0, 9.5],
                "temperature_2m_max": [19.0, 21.0]
            }
        }"#;
        let report = parse_open_meteo(sample, 48.85, 2.35, 1000).unwrap();
        assert_eq!(icon(report.code, report.is_day), "cloud-rain");
        assert_eq!(describe(report.code), "Rain");
        assert_eq!(format_temp(report.temp_c, false), "18\u{00b0}");
        assert_eq!(format_temp(0.0, true), "32\u{00b0}");
        assert_eq!(report.days.len(), 2);
        assert!(report.is_fresh(48.85, 2.35, 30, 1500));
        assert!(!report.is_fresh(48.85, 2.35, 30, 3000), "expired after 30 min");
        assert!(!report.is_fresh(52.52, 13.40, 30, 1500), "coords moved");

        let path = std::env::temp_dir().join(format!("yokoso-weather-{}.json", std::process::id()));
        report.save_to(&path).unwrap();
        let loaded = Report::load_from(&path).unwrap();
        assert_eq!(loaded, report);
        let _ = std::fs::remove_file(&path);
    }
}
