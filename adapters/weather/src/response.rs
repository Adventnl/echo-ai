use serde::Deserialize;

use super::{Forecast, WeatherError};

#[derive(Deserialize)]
pub(super) struct GeocodingResponse {
    #[serde(default)]
    pub(super) results: Vec<Location>,
}

#[derive(Deserialize)]
pub(super) struct Location {
    name: String,
    admin1: Option<String>,
    country: String,
    pub(super) latitude: f64,
    pub(super) longitude: f64,
}

#[derive(Deserialize)]
pub(super) struct ForecastResponse {
    pub(super) daily: Daily,
}

#[derive(Deserialize)]
pub(super) struct Daily {
    time: Vec<String>,
    weather_code: Vec<Option<u8>>,
    temperature_2m_max: Vec<Option<f32>>,
    temperature_2m_min: Vec<Option<f32>>,
    precipitation_probability_max: Vec<Option<u8>>,
}

impl Daily {
    pub(super) fn for_location(
        self,
        location: Location,
        day: usize,
    ) -> Result<Forecast, WeatherError> {
        let missing = WeatherError::Unavailable;
        let code = self
            .weather_code
            .get(day)
            .copied()
            .flatten()
            .ok_or(missing)?;
        Ok(Forecast {
            place: location.name,
            region: location.admin1,
            country: location.country,
            date: self
                .time
                .into_iter()
                .nth(day)
                .ok_or(WeatherError::Unavailable)?,
            summary: conditions(code).ok_or(WeatherError::Unavailable)?,
            high_celsius: self
                .temperature_2m_max
                .get(day)
                .copied()
                .flatten()
                .ok_or(WeatherError::Unavailable)?,
            low_celsius: self
                .temperature_2m_min
                .get(day)
                .copied()
                .flatten()
                .ok_or(WeatherError::Unavailable)?,
            precipitation_chance_percent: self
                .precipitation_probability_max
                .get(day)
                .copied()
                .flatten()
                .filter(|value| *value <= 100),
        })
    }
}

fn conditions(code: u8) -> Option<&'static str> {
    Some(match code {
        0 => "clear",
        1 => "mostly clear",
        2 => "partly cloudy",
        3 => "overcast",
        45 | 48 => "fog",
        51 | 53 | 55 => "drizzle",
        56 | 57 => "freezing drizzle",
        61 | 63 | 65 => "rain",
        66 | 67 => "freezing rain",
        71 | 73 | 75 | 77 => "snow",
        80..=82 => "rain showers",
        85 | 86 => "snow showers",
        95 => "thunderstorms",
        96 | 99 => "thunderstorms with hail",
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
