//! Weather from wttr.in: the current conditions every 15 minutes (retried
//! after 1, 2, 4... minutes while it fails), the three-day forecast only
//! while a weather popup shows it.

use crate::state::Hub;
use crate::state::PopupKind;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

/// Two decimals (~1 km): the same forecast without the exact location.
const LOCATION: &str = "19.55,-99.14";
const DEFAULT_CITY: &str = "Ciudad de México, México";
const FORECAST_MAX_AGE: Duration = Duration::from_secs(1800);

#[derive(Clone, PartialEq)]
pub struct Weather {
    /// wttr.in's weather code ("113"), drawn as a glyph.
    pub code: Option<String>,
    pub temp: String,
    pub city: String,
    pub condition: String,
    pub humidity: String,
    pub wind: String,
    pub available: bool,
    pub forecast: Vec<Day>,
    pub forecast_failed: bool,
    pub forecast_loading: bool,
}

impl Default for Weather {
    fn default() -> Self {
        Weather {
            code: None,
            temp: "N/A".into(),
            city: DEFAULT_CITY.into(),
            condition: "Loading...".into(),
            humidity: "N/A".into(),
            wind: "N/A".into(),
            available: false,
            forecast: Vec::new(),
            forecast_failed: false,
            forecast_loading: false,
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Day {
    pub label: String,
    pub code: String,
    pub condition: String,
    pub max_c: String,
    pub min_c: String,
    pub rain_chance: u32,
}

/// Nerd Font glyph and its color role for a wttr.in weather code.
pub fn glyph(code: Option<&str>) -> (&'static str, Tone) {
    let Some(code) = code else { return ("󰖐", Tone::Muted) };
    match code {
        "113" => ("󰖙", Tone::Sun),
        "116" => ("󰖕", Tone::Sun),
        "119" | "122" => ("󰖐", Tone::Muted),
        "143" | "149" | "152" | "248" | "260" => ("󰖑", Tone::Muted),
        "176" | "263" | "266" | "293" | "296" | "353" => ("󰼳", Tone::Rain),
        "200" | "386" | "392" => ("󰙾", Tone::Storm),
        "389" => ("󰖓", Tone::Storm),
        "227" | "320" | "323" | "326" | "368" | "230" | "329" | "332" | "335" | "338" | "371" | "395" => ("󰖘", Tone::Snow),
        _ => ("󰖖", Tone::Rain),
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Sun,
    Rain,
    Storm,
    Snow,
    Muted,
}

fn fetch(agent: &ureq::Agent, format: &str) -> Option<String> {
    let url = format!("https://wttr.in/{LOCATION}?format={format}");
    agent.get(&url).call().ok()?.body_mut().read_to_string().ok()
}

/// `%l|%x...` is not enough to know the code, so the pill uses j1's
/// current_condition too: one small request ("format=j2" has no forecast).
fn current(agent: &ureq::Agent) -> Option<Weather> {
    let text = fetch(agent, "j2")?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let c = v["current_condition"].get(0)?;
    let area = &v["nearest_area"][0];
    let city = match (area["areaName"][0]["value"].as_str(), area["country"][0]["value"].as_str()) {
        (Some(a), Some(c)) if !a.is_empty() => format!("{a}, {c}"),
        _ => DEFAULT_CITY.into(),
    };
    let temp = c["temp_C"].as_str()?;
    let sign = if temp.starts_with('-') { "" } else { "+" };
    Some(Weather {
        code: c["weatherCode"].as_str().map(Into::into),
        temp: format!("{sign}{temp}°C"),
        city,
        condition: c["weatherDesc"][0]["value"].as_str().unwrap_or_default().trim().to_owned(),
        humidity: format!("{}%", c["humidity"].as_str().unwrap_or("?")),
        wind: format!("{}{}km/h", wind_arrow(c["winddirDegree"].as_str().and_then(|d| d.parse().ok())), c["windspeedKmph"].as_str().unwrap_or("?")),
        available: true,
        ..Weather::default()
    })
}

/// The arrow wttr.in's %w shows: where the wind blows to.
fn wind_arrow(degrees: Option<f32>) -> &'static str {
    let Some(d) = degrees else { return "" };
    ["↓", "↙", "←", "↖", "↑", "↗", "→", "↘"][((d / 45.0).round() as usize) % 8]
}

fn forecast(agent: &ureq::Agent) -> Option<Vec<Day>> {
    let text = fetch(agent, "j1")?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let days = v["weather"].as_array()?;
    if days.is_empty() {
        return None;
    }
    Some(
        days.iter()
            .take(3)
            .enumerate()
            .map(|(i, day)| {
                let hours = day["hourly"].as_array().cloned().unwrap_or_default();
                let midday = hours.iter().find(|h| h["time"] == "1200").or(hours.get(hours.len() / 2)).cloned().unwrap_or_default();
                let date = chrono::NaiveDate::parse_from_str(day["date"].as_str().unwrap_or_default(), "%Y-%m-%d").ok();
                Day {
                    label: if i == 0 { "Today".into() } else { date.map(|d| d.format("%a").to_string()).unwrap_or_default() },
                    code: midday["weatherCode"].as_str().unwrap_or_default().to_owned(),
                    condition: midday["weatherDesc"][0]["value"].as_str().unwrap_or_default().trim().to_owned(),
                    max_c: day["maxtempC"].as_str().unwrap_or_default().to_owned(),
                    min_c: day["mintempC"].as_str().unwrap_or_default().to_owned(),
                    rain_chance: hours.iter().filter_map(|h| h["chanceofrain"].as_str()?.parse().ok()).max().unwrap_or(0),
                }
            })
            .collect(),
    )
}

fn backoff(failures: u32, normal: Duration) -> Duration {
    if failures == 0 { normal } else { Duration::from_secs(60 * 2u64.pow((failures - 1).min(4))).min(Duration::from_secs(900)) }
}

/// true: fetch the conditions now; false: only look whether the forecast
/// is due (a popup opened).
static REFRESH: std::sync::OnceLock<std::sync::mpsc::Sender<bool>> = std::sync::OnceLock::new();

/// Fetches the conditions again now (a click on the pill).
pub fn refresh() {
    if let Some(tx) = REFRESH.get() {
        let _ = tx.send(true);
    }
}

/// A weather popup opened: fetch the forecast if it is due.
pub fn wake() {
    if let Some(tx) = REFRESH.get() {
        let _ = tx.send(false);
    }
}

pub fn spawn(hub: Arc<Hub>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = REFRESH.set(tx);
    crate::state::spawn("weather", move || {
        let agent = super::http();
        let mut failures = 0;
        let mut next = Instant::now();
        let mut forecast_failures = 0;
        let mut forecast_at: Option<Instant> = None;
        loop {
            if Instant::now() >= next {
                hub.update(|s| {
                    s.weather.condition = "Loading...".into();
                    true
                });
                match current(&agent) {
                    Some(w) => {
                        failures = 0;
                        hub.update(|s| {
                            let keep = std::mem::take(&mut s.weather.forecast);
                            s.weather = Weather { forecast: keep, forecast_failed: s.weather.forecast_failed, ..w };
                            true
                        });
                    }
                    None => {
                        failures += 1;
                        hub.update(|s| {
                            let keep = std::mem::take(&mut s.weather.forecast);
                            s.weather = Weather {
                                condition: "Weather unavailable".into(),
                                forecast: keep,
                                forecast_failed: s.weather.forecast_failed,
                                ..Weather::default()
                            };
                            true
                        });
                    }
                }
                next = Instant::now() + backoff(failures, Duration::from_secs(900));
            }
            let viewing = hub.is_open(PopupKind::Weather);
            let forecast_due = forecast_at.map(|t| t + backoff(forecast_failures, FORECAST_MAX_AGE));
            if viewing && forecast_due.is_none_or(|due| Instant::now() >= due) {
                forecast_at = Some(Instant::now());
                hub.update(|s| {
                    s.weather.forecast_loading = true;
                    true
                });
                let result = forecast(&agent);
                hub.update(|s| {
                    s.weather.forecast_loading = false;
                    match result {
                        Some(days) => {
                            forecast_failures = 0;
                            s.weather.forecast = days;
                            s.weather.forecast_failed = false;
                        }
                        None => {
                            forecast_failures += 1;
                            s.weather.forecast_failed = true;
                        }
                    }
                    true
                });
            }
            let mut wait = next.saturating_duration_since(Instant::now());
            if viewing && let Some(due) = forecast_at.map(|t| t + backoff(forecast_failures, FORECAST_MAX_AGE)) {
                wait = wait.min(due.saturating_duration_since(Instant::now()));
            }
            match rx.recv_timeout(wait.max(Duration::from_millis(100))) {
                Ok(true) => next = Instant::now(),
                Ok(false) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
        }
    });
}
