use std::time::Duration;

use reqwest::Client;
use serde::{Serialize, de::DeserializeOwned};

mod response;

use response::{ForecastResponse, GeocodingResponse};

const GEOCODING_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
const FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast";
const MAX_RESPONSE_BYTES: usize = 32 * 1024;
pub const MAX_DAYS_AHEAD: u8 = 6;

#[derive(Debug, thiserror::Error)]
pub enum WeatherError {
    #[error("invalid_location_or_day")]
    InvalidRequest,
    #[error("location_not_found")]
    LocationNotFound,
    #[error("forecast_unavailable")]
    Unavailable,
}

#[derive(Serialize)]
pub struct Forecast {
    pub place: String,
    pub region: Option<String>,
    pub country: String,
    pub date: String,
    pub summary: &'static str,
    pub high_celsius: f32,
    pub low_celsius: f32,
    pub precipitation_chance_percent: Option<u8>,
}

#[derive(Clone)]
pub struct WeatherClient(Client);

impl WeatherClient {
    pub fn new() -> Result<Self, WeatherError> {
        Client::builder()
            .timeout(Duration::from_secs(4))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map(Self)
            .map_err(|_| WeatherError::Unavailable)
    }

    pub async fn forecast(&self, place: &str, days_ahead: u8) -> Result<Forecast, WeatherError> {
        let place = place.trim();
        if !(2..=120).contains(&place.len())
            || place.chars().any(char::is_control)
            || days_ahead > MAX_DAYS_AHEAD
        {
            return Err(WeatherError::InvalidRequest);
        }

        let geocoding: GeocodingResponse = fetch(self.0.get(GEOCODING_URL).query(&[
            ("name", place),
            ("count", "1"),
            ("language", "en"),
        ]))
        .await?;
        let location = geocoding
            .results
            .into_iter()
            .next()
            .ok_or(WeatherError::LocationNotFound)?;
        let forecast: ForecastResponse = fetch(self.0.get(FORECAST_URL).query(&[
            ("latitude", location.latitude.to_string()),
            ("longitude", location.longitude.to_string()),
            ("timezone", "auto".into()),
            ("forecast_days", (days_ahead + 1).to_string()),
            ("daily", "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max".into()),
        ]))
        .await?;
        forecast
            .daily
            .for_location(location, usize::from(days_ahead))
    }
}

async fn fetch<T: DeserializeOwned>(request: reqwest::RequestBuilder) -> Result<T, WeatherError> {
    let mut response = request
        .send()
        .await
        .map_err(|_| WeatherError::Unavailable)?;
    if !response.status().is_success() {
        return Err(WeatherError::Unavailable);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| WeatherError::Unavailable)?
    {
        if chunk.len() > MAX_RESPONSE_BYTES - body.len() {
            return Err(WeatherError::Unavailable);
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| WeatherError::Unavailable)
}
