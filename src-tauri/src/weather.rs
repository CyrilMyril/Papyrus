use chrono::Utc;
use serde::Deserialize;

use crate::models::{LocationData, WeatherData};

#[derive(Debug, Deserialize)]
struct GeoSearchResponse {
    results: Option<Vec<GeoSearchItem>>,
}

#[derive(Debug, Deserialize)]
struct GeoSearchItem {
    name: String,
    admin1: Option<String>,
    country: Option<String>,
    latitude: f64,
    longitude: f64,
    timezone: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IpWhoIsResponse {
    success: Option<bool>,
    city: Option<String>,
    region: Option<String>,
    country: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct GeoJsResponse {
    city: Option<String>,
    region: Option<String>,
    country: Option<String>,
    latitude: Option<String>,
    longitude: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenMeteoForecastResponse {
    current: OpenMeteoCurrent,
    daily: Option<OpenMeteoDaily>,
}

#[derive(Debug, Deserialize)]
struct OpenMeteoCurrent {
    temperature_2m: f64,
    apparent_temperature: Option<f64>,
    relative_humidity_2m: Option<i32>,
    weather_code: i32,
    cloud_cover: Option<i32>,
    wind_speed_10m: Option<f64>,
    is_day: Option<i32>,
}

#[derive(Debug, Deserialize)]
struct OpenMeteoDaily {
    sunrise: Option<Vec<String>>,
    sunset: Option<Vec<String>>,
}

pub fn map_wmo_code(code: i32) -> (&'static str, &'static str) {
    match code {
        0 => ("clear", "Clear Sky"),
        1 => ("clear", "Mainly Clear"),
        2 => ("partly_cloudy", "Partly Cloudy"),
        3 => ("cloudy", "Overcast"),
        45 | 48 => ("fog", "Foggy"),
        51 | 53 | 55 | 56 | 57 => ("drizzle", "Drizzle"),
        61 | 63 | 65 | 66 | 67 | 80 | 81 | 82 => ("rain", "Rain"),
        71 | 73 | 75 | 77 | 85 | 86 => ("snow", "Snow"),
        95 | 96 | 99 => ("thunderstorm", "Thunderstorm"),
        _ => ("cloudy", "Cloudy"),
    }
}

pub async fn search_cities(query: &str) -> Result<Vec<LocationData>, String> {
    let trimmed = query.trim();
    if trimmed.len() < 2 {
        return Ok(Vec::new());
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[("name", trimmed), ("count", "6"), ("language", "en"), ("format", "json")])
        .send()
        .await
        .map_err(|e| format!("City search failed: {e}"))?;

    let parsed: GeoSearchResponse = resp
        .json()
        .await
        .map_err(|e| format!("Failed parsing city search response: {e}"))?;

    Ok(parsed
        .results
        .unwrap_or_default()
        .into_iter()
        .map(|r| LocationData {
            city: r.name,
            region: r.admin1,
            country: r.country,
            latitude: r.latitude,
            longitude: r.longitude,
            timezone: r.timezone,
        })
        .collect())
}

pub async fn detect_ip_location() -> Result<LocationData, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;

    if let Ok(resp) = client.get("https://ipwho.is/").send().await {
        if let Ok(ip) = resp.json::<IpWhoIsResponse>().await {
            if ip.success.unwrap_or(true) {
                if let (Some(lat), Some(lon)) = (ip.latitude, ip.longitude) {
                    return Ok(LocationData {
                        city: ip.city.unwrap_or_else(|| "Current Location".to_string()),
                        region: ip.region,
                        country: ip.country,
                        latitude: lat,
                        longitude: lon,
                        timezone: None,
                    });
                }
            }
        }
    }

    let resp = client
        .get("https://get.geojs.io/v1/ip/geo.json")
        .send()
        .await
        .map_err(|e| format!("IP geolocation request failed: {e}"))?;

    let geo: GeoJsResponse = resp
        .json()
        .await
        .map_err(|e| format!("Failed parsing IP geolocation: {e}"))?;

    let lat = geo
        .latitude
        .as_deref()
        .and_then(|s| s.parse::<f64>().ok())
        .ok_or_else(|| "Missing latitude in geolocation response".to_string())?;
    let lon = geo
        .longitude
        .as_deref()
        .and_then(|s| s.parse::<f64>().ok())
        .ok_or_else(|| "Missing longitude in geolocation response".to_string())?;

    Ok(LocationData {
        city: geo.city.unwrap_or_else(|| "Current Location".to_string()),
        region: geo.region,
        country: geo.country,
        latitude: lat,
        longitude: lon,
        timezone: None,
    })
}

pub fn parse_forecast_json(raw: &str, unit: &str) -> Result<WeatherData, String> {
    let parsed: OpenMeteoForecastResponse =
        serde_json::from_str(raw).map_err(|e| format!("Failed parsing weather response: {e}"))?;
    let c = parsed.current;
    let temp_c = c.temperature_2m;
    let temp_f = temp_c * 9.0 / 5.0 + 32.0;
    let apparent_c = c.apparent_temperature.unwrap_or(temp_c);
    let apparent_f = apparent_c * 9.0 / 5.0 + 32.0;
    let (condition, description) = map_wmo_code(c.weather_code);
    let sunrise = parsed
        .daily
        .as_ref()
        .and_then(|d| d.sunrise.as_ref())
        .and_then(|v| v.first())
        .cloned();
    let sunset = parsed
        .daily
        .as_ref()
        .and_then(|d| d.sunset.as_ref())
        .and_then(|v| v.first())
        .cloned();

    Ok(WeatherData {
        temperature_c: temp_c,
        temperature_f: temp_f,
        apparent_c,
        apparent_f,
        humidity: c.relative_humidity_2m.unwrap_or(50),
        wind_kph: c.wind_speed_10m.unwrap_or(0.0),
        cloud_cover: c.cloud_cover.unwrap_or(0),
        weather_code: c.weather_code,
        condition: condition.to_string(),
        description: description.to_string(),
        is_day: c.is_day.unwrap_or(1) == 1,
        sunrise,
        sunset,
        unit: unit.to_string(),
        updated_at: Utc::now().timestamp(),
    })
}

pub async fn fetch_weather(lat: f64, lon: f64, unit: &str) -> Result<WeatherData, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,apparent_temperature,relative_humidity_2m,is_day,weather_code,cloud_cover,wind_speed_10m&daily=sunrise,sunset&timezone=auto&forecast_days=1"
    );

    let text = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Weather request failed: {e}"))?
        .text()
        .await
        .map_err(|e| format!("Failed reading weather body: {e}"))?;

    parse_forecast_json(&text, unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wmo_mapping_covers_core_conditions() {
        assert_eq!(map_wmo_code(0), ("clear", "Clear Sky"));
        assert_eq!(map_wmo_code(63), ("rain", "Rain"));
        assert_eq!(map_wmo_code(73), ("snow", "Snow"));
        assert_eq!(map_wmo_code(95), ("thunderstorm", "Thunderstorm"));
    }

    #[test]
    fn parses_open_meteo_payload() {
        let sample = r#"{
            "current": {
                "temperature_2m": 20.0,
                "apparent_temperature": 19.5,
                "relative_humidity_2m": 58,
                "weather_code": 2,
                "cloud_cover": 35,
                "wind_speed_10m": 12.4,
                "is_day": 1
            },
            "daily": {
                "sunrise": ["2026-12-07T07:10"],
                "sunset": ["2026-12-07T16:35"]
            }
        }"#;
        let wx = parse_forecast_json(sample, "f").expect("parse open meteo");
        assert_eq!(wx.condition, "partly_cloudy");
        assert!((wx.temperature_f - 68.0).abs() < 0.01);
        assert_eq!(wx.unit, "f");
        assert!(wx.is_day);
    }
}
