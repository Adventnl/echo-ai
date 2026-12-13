use std::collections::BTreeMap;

use echo_protocol::dot::Animation;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const LED_COUNT: usize = 12;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Listening,
    Thinking,
    Speaking,
    Complete,
    Error,
}

impl Phase {
    pub const ALL: [Self; 5] = [
        Self::Listening,
        Self::Thinking,
        Self::Speaking,
        Self::Complete,
        Self::Error,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Listening => "listening",
            Self::Thinking => "thinking",
            Self::Speaking => "speaking",
            Self::Complete => "complete",
            Self::Error => "error",
        }
    }
}

pub type Palettes = BTreeMap<Phase, Vec<String>>;

pub fn normalize(mut colors: Vec<String>) -> Option<Vec<String>> {
    if !matches!(colors.len(), 1 | LED_COUNT) || colors.iter().any(|color| rgb(color).is_none()) {
        return None;
    }
    colors
        .iter_mut()
        .for_each(|color| color.make_ascii_lowercase());
    Some(colors)
}

fn rgb(value: &str) -> Option<[u8; 3]> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let number = u32::from_str_radix(hex, 16).ok()?;
    let [_, red, green, blue] = number.to_be_bytes();
    Some([red, green, blue])
}

pub fn defaults(config: &Map<String, Value>) -> Palettes {
    let scene = config
        .get("ledScene")
        .and_then(Value::as_str)
        .unwrap_or("standard");
    let (listen, think) = match scene {
        "custom" => (
            color(config, "ledListenColor", "#00b400"),
            color(config, "ledThinkColor", "#00c800"),
        ),
        "airy" => (vec!["#5096c8".into()], vec!["#96cdff".into()]),
        "malevolent" => (vec!["#6e002d".into()], vec!["#d22d00".into()]),
        "pride" => {
            let colors = [
                "#bf0000", "#bf5f00", "#bfbf00", "#5fbf00", "#00bf00", "#00bf5f", "#00bfbf",
                "#005fbf", "#0000bf", "#5f00bf", "#bf00bf", "#bf005f",
            ]
            .map(str::to_owned)
            .to_vec();
            (colors.clone(), colors)
        }
        _ => (vec!["#00b400".into()], vec!["#00c800".into()]),
    };
    BTreeMap::from([
        (Phase::Listening, listen),
        (Phase::Thinking, think.clone()),
        (Phase::Speaking, think.clone()),
        (Phase::Complete, vec!["#000000".into()]),
        (Phase::Error, think),
    ])
}

fn color(config: &Map<String, Value>, key: &str, fallback: &str) -> Vec<String> {
    vec![
        config
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| rgb(value).is_some())
            .unwrap_or(fallback)
            .to_ascii_lowercase(),
    ]
}

pub fn animation(phase: Phase, colors: &[String]) -> Animation {
    let mut colors: Vec<_> = colors.iter().filter_map(|color| rgb(color)).collect();
    let (pattern, period_ms, ttl_seconds) = match phase {
        Phase::Listening => ("solid", 0, 30),
        Phase::Thinking if colors.len() == 1 => {
            colors.push(colors[0].map(|channel| channel / 3));
            ("spin", 80, 45)
        }
        Phase::Thinking => ("rotate", 80, 45),
        Phase::Speaking => ("meter", 0, 46),
        Phase::Complete => ("solid", 0, 1),
        Phase::Error => ("pulse", 220, 1),
    };
    Animation {
        pattern,
        colors,
        period_ms,
        ttl_seconds,
        listening: phase == Phase::Listening,
    }
}

pub fn preview(colors: &[String]) -> Animation {
    Animation {
        pattern: "solid",
        colors: colors.iter().filter_map(|color| rgb(color)).collect(),
        period_ms: 0,
        ttl_seconds: 3,
        listening: false,
    }
}

pub fn volume_level(percent: u8) -> u8 {
    if percent == 0 {
        0
    } else {
        57 + 2 * (((u16::from(percent) - 1) * 35 + 49) / 99) as u8
    }
}

pub fn volume_fraction(level: u8) -> f64 {
    match level {
        0 => 0.0,
        1..=57 => 0.01,
        _ => (1.0 + f64::from(level.min(127) - 57) * 99.0 / 70.0) / 100.0,
    }
}
