//! Lightweight WeatherAPI client matching Flutter's `WeatherTimeWidget` (100% optional).

use std::time::Duration;

use serde_json::Value;

use crate::error::TransportError;

/// Semantic weather icon category for `WeatherTimeWidget`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeatherIconKind {
    #[default]
    Clear,
    Cloudy,
    Rain,
    Storm,
    Fog,
}

/// Snapshot displayed in the top-right `WeatherTimeWidget`.
#[derive(Debug, Clone, Default)]
pub struct WeatherSnapshot {
    pub temp_c: Option<f32>,
    pub condition: String,
    pub icon_kind: WeatherIconKind,
    pub city: String,
    pub is_live: bool,
}

/// Fetch current weather from WeatherAPI if `api_key` is configured (never logs the key).
pub fn fetch_weather_blocking(
    api_key: &str,
    city: &str,
) -> Result<WeatherSnapshot, TransportError> {
    let key = api_key.trim();
    if key.is_empty() || key.contains("your_weather_api_key") {
        return Ok(WeatherSnapshot {
            city: city.to_owned(),
            condition: "Offline".to_owned(),
            ..WeatherSnapshot::default()
        });
    }

    let url = format!("http://api.weatherapi.com/v1/current.json?key={key}&q={city}&aqi=no");
    let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(5))).build();
    let agent: ureq::Agent = config.into();
    let mut resp = agent
        .get(&url)
        .call()
        .map_err(|_| TransportError::Mjpeg("weather API request failed".to_owned()))?;
    let body = resp
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
        .map_err(|_| TransportError::Mjpeg("weather API body read failed".to_owned()))?;

    parse_weather_json(&body, city)
}

/// Parse a WeatherAPI `current.json` response body cleanly.
pub fn parse_weather_json(body: &str, city: &str) -> Result<WeatherSnapshot, TransportError> {
    let root: Value = serde_json::from_str(body)?;
    let cur = root.get("current");
    let temp_c = cur
        .and_then(|c| c.get("temp_c"))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map(|v| v as f32);
    let desc = cur
        .and_then(|c| c.get("condition"))
        .and_then(|c| c.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("Clear");
    let lower = desc.to_ascii_lowercase();
    let icon_kind = if lower.contains("thunder") || lower.contains("storm") {
        WeatherIconKind::Storm
    } else if lower.contains("rain") || lower.contains("drizzle") {
        WeatherIconKind::Rain
    } else if lower.contains("fog") || lower.contains("mist") {
        WeatherIconKind::Fog
    } else if lower.contains("clear") || lower.contains("sunny") {
        WeatherIconKind::Clear
    } else {
        WeatherIconKind::Cloudy
    };

    Ok(WeatherSnapshot {
        temp_c,
        condition: desc.to_owned(),
        icon_kind,
        city: city.to_owned(),
        is_live: temp_c.is_some(),
    })
}
