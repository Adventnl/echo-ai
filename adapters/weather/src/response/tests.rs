use super::*;

fn location() -> Location {
    serde_json::from_str(
        r#"{"name":"Moscow","latitude":55.75,"longitude":37.62,"country":"Russia"}"#,
    )
    .unwrap()
}

fn daily() -> Daily {
    serde_json::from_str(
        r#"{
            "time":["2026-12-07","2026-12-08"],
            "weather_code":[3,73],
            "temperature_2m_max":[1.0,-2.1],
            "temperature_2m_min":[-2.3,-5.4],
            "precipitation_probability_max":[null,65]
        }"#,
    )
    .unwrap()
}

#[test]
fn selects_tomorrow_in_the_forecast_location() {
    let tomorrow = daily().for_location(location(), 1).unwrap();
    assert_eq!(tomorrow.place, "Moscow");
    assert_eq!(tomorrow.country, "Russia");
    assert_eq!(tomorrow.date, "2026-12-08");
    assert_eq!(tomorrow.summary, "snow");
    assert_eq!(tomorrow.high_celsius, -2.1);
    assert_eq!(tomorrow.low_celsius, -5.4);
    assert_eq!(tomorrow.precipitation_chance_percent, Some(65));
}

#[test]
fn missing_days_and_conditions_fail_without_guessing() {
    assert!(matches!(
        daily().for_location(location(), 2),
        Err(WeatherError::Unavailable)
    ));
    let mut incomplete = daily();
    incomplete.weather_code[0] = None;
    assert!(matches!(
        incomplete.for_location(location(), 0),
        Err(WeatherError::Unavailable)
    ));
    assert!(
        daily()
            .for_location(location(), 0)
            .unwrap()
            .precipitation_chance_percent
            .is_none()
    );
}
