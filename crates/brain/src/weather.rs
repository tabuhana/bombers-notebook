//! The real forecast, from Open-Meteo, which is free and needs no account. It only ever hears
//! which town the user picked.

use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use reqwest::{Client, Url};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use shared::see::{Day, Hour, Now, Sky, Town, Weather};
use tokio::time::sleep;

use crate::moon;

pub const FORECAST: &str = "https://api.open-meteo.com/v1/forecast";
const TOWNS: &str = "https://geocoding-api.open-meteo.com/v1/search";
const NOW: &str = "temperature_2m,apparent_temperature,relative_humidity_2m,is_day,weather_code,\
                   wind_speed_10m,wind_direction_10m";
const HOURS: &str = "temperature_2m,precipitation_probability,weather_code,is_day,precipitation,\
                     wind_speed_10m,wind_direction_10m";
const DAYS: &str = "weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,\
                    precipitation_probability_max,wind_speed_10m_max";
const ANSWERS_WITHIN: Duration = Duration::from_secs(20);
const GOOD_FOR: Duration = Duration::from_mins(30);
/// Short, so that a PC that slept has the weather soon after.
const LOOKS_EVERY: Duration = Duration::from_mins(1);

const NO_TOWN: &str = "Pick a place for the weather first";
pub const NO_ANSWER: &str = "The forecast can't be reached right now";

/// In plain words.
pub type Trouble = String;

/// The town and its last forecast, so that there is one before the internet has answered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    town: Town,
    #[serde(deserialize_with = "if_whole")]
    weather: Option<Weather>,
}

/// One that an older Bombers kept can have less in it. Then it is asked for again, and the town stays.
fn if_whole<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Weather>, D::Error> {
    let said = Option::<serde_json::Value>::deserialize(from)?;
    Ok(said.and_then(|said| serde_json::from_value(said).ok()))
}

pub fn file(home: &Path) -> PathBuf {
    home.join("weather.json")
}

/// The forecast of the one before goes with it.
pub fn pick(file: &Path, town: Town) -> Result<(), Trouble> {
    if !town.is_a_place() {
        return Err("That place isn't on the map".into());
    }
    keep(
        file,
        &Kept {
            town,
            weather: None,
        },
    )
}

fn keep(file: &Path, kept: &Kept) -> Result<(), Trouble> {
    let trouble = |why: String| format!("The place for the weather couldn't be saved: {why}");
    let kept = serde_json::to_string(kept).map_err(|why| trouble(why.to_string()))?;
    let new = file.with_extension("new");
    std::fs::write(&new, kept)
        .and_then(|()| std::fs::rename(&new, file))
        .map_err(|why| trouble(why.to_string()))
}

fn kept(file: &Path) -> Option<Kept> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

/// The one that was picked.
pub fn town(file: &Path) -> Result<Town, Trouble> {
    Ok(kept(file).ok_or(NO_TOWN)?.town)
}

pub fn is_good(at: Timestamp, good_for: Duration) -> bool {
    let age = Timestamp::now().duration_since(at);
    !age.is_negative() && age.unsigned_abs() < good_for
}

/// Says it at once and whenever there is a newer one, until it is stopped.
pub async fn keep_up(file: PathBuf, say: impl Fn(Result<Weather, Trouble>)) {
    let Some(mut kept) = kept(&file) else {
        return say(Err(NO_TOWN.into()));
    };
    let mut is_silent = match &kept.weather {
        Some(weather) => {
            say(Ok(weather.clone()));
            false
        }
        None => true,
    };
    loop {
        let weather = kept.weather.as_ref();
        if !weather.is_some_and(|weather| is_good(weather.at, GOOD_FOR)) {
            match forecast(&kept.town).await {
                Ok(weather) => {
                    kept.weather = Some(weather.clone());
                    // Then it is asked for again the next time.
                    let _ = keep(&file, &kept);
                    is_silent = false;
                    say(Ok(weather));
                }
                Err(why) if is_silent => {
                    is_silent = false;
                    say(Err(why));
                }
                // The old one says when it is from.
                Err(_) => {}
            }
        }
        sleep(LOOKS_EVERY).await;
    }
}

async fn forecast(town: &Town) -> Result<Weather, Trouble> {
    let (north, east) = (town.north.to_string(), town.east.to_string());
    let asked = [
        ("latitude", north.as_str()),
        ("longitude", east.as_str()),
        ("current", NOW),
        ("hourly", HOURS),
        ("daily", DAYS),
        ("timezone", "auto"),
        ("forecast_days", "10"),
        ("forecast_hours", "48"),
        // As far as midnight, however late it is there.
        ("past_hours", "24"),
        ("temperature_unit", "celsius"),
        ("wind_speed_unit", "kmh"),
    ];
    let said: Said = ask(FORECAST, &asked).await?;
    said.read(town, Timestamp::now())
        .ok_or_else(|| NO_ANSWER.into())
}

pub async fn towns(words: &str) -> Result<Vec<Town>, Trouble> {
    let words = words.trim();
    // One letter finds nothing there either.
    if words.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let asked = [
        ("name", words),
        ("count", "10"),
        ("language", "en"),
        ("format", "json"),
    ];
    let found: Found = ask(TOWNS, &asked).await?;
    Ok(found.results.into_iter().map(Place::town).collect())
}

pub async fn ask<T: DeserializeOwned>(address: &str, with: &[(&str, &str)]) -> Result<T, Trouble> {
    let trouble = |_| NO_ANSWER.to_owned();
    let address = Url::parse_with_params(address, with).map_err(|_| NO_ANSWER)?;
    let client = Client::builder().timeout(ANSWERS_WITHIN).build();
    let asked = client.map_err(trouble)?.get(address).send().await;
    let answer = asked.and_then(reqwest::Response::error_for_status);
    answer.map_err(trouble)?.json().await.map_err(trouble)
}

#[derive(Deserialize)]
struct Found {
    /// Left out when there are none.
    #[serde(default)]
    results: Vec<Place>,
}

#[derive(Deserialize)]
struct Place {
    name: String,
    latitude: f64,
    longitude: f64,
    admin1: Option<String>,
    country: Option<String>,
}

impl Place {
    fn town(self) -> Town {
        let within: Vec<String> = [self.admin1, self.country].into_iter().flatten().collect();
        Town {
            name: self.name,
            within: within.join(", "),
            north: self.latitude,
            east: self.longitude,
        }
    }
}

#[derive(Deserialize)]
struct Said {
    timezone: String,
    current: Current,
    hourly: Hourly,
    daily: Daily,
}

#[derive(Deserialize)]
struct Current {
    time: String,
    temperature_2m: f64,
    apparent_temperature: f64,
    relative_humidity_2m: f64,
    is_day: u8,
    weather_code: u8,
    wind_speed_10m: f64,
    wind_direction_10m: f64,
}

#[derive(Deserialize)]
struct Hourly {
    time: Vec<String>,
    temperature_2m: Vec<f64>,
    precipitation_probability: Vec<Option<f64>>,
    weather_code: Vec<u8>,
    is_day: Vec<u8>,
    precipitation: Vec<Option<f64>>,
    wind_speed_10m: Vec<f64>,
    wind_direction_10m: Vec<f64>,
}

#[derive(Deserialize)]
struct Daily {
    time: Vec<String>,
    weather_code: Vec<u8>,
    temperature_2m_max: Vec<f64>,
    temperature_2m_min: Vec<f64>,
    sunrise: Vec<String>,
    sunset: Vec<String>,
    precipitation_probability_max: Vec<Option<f64>>,
    wind_speed_10m_max: Vec<f64>,
}

impl Said {
    /// None when a part of it is missing, so that nothing is shown that nobody said.
    fn read(self, town: &Town, at: Timestamp) -> Option<Weather> {
        let Self {
            timezone: zone,
            current,
            hourly,
            daily,
        } = self;
        let hour = |n: usize| {
            let when: DateTime = hourly.time[n].parse().ok()?;
            Some(Hour {
                day: when.date(),
                time: when.time(),
                sky: sky(*hourly.weather_code.get(n)?),
                is_day: *hourly.is_day.get(n)? == 1,
                degrees: *hourly.temperature_2m.get(n)?,
                wet: hourly.precipitation_probability.get(n)?.unwrap_or(0.0),
                rain: hourly.precipitation.get(n)?.unwrap_or(0.0),
                wind: *hourly.wind_speed_10m.get(n)?,
                wind_from: *hourly.wind_direction_10m.get(n)?,
            })
        };
        let clock = TimeZone::get(&zone).unwrap_or(TimeZone::UTC);
        let time = |when: &String| when.parse().ok().map(DateTime::time);
        let day = |n: usize| {
            let day = daily.time[n].parse().ok()?;
            Some(Day {
                day,
                moon: moon::on(day, &clock, town.north, town.east)?,
                sky: sky(*daily.weather_code.get(n)?),
                high: *daily.temperature_2m_max.get(n)?,
                low: *daily.temperature_2m_min.get(n)?,
                wet: daily.precipitation_probability_max.get(n)?.unwrap_or(0.0),
                wind: *daily.wind_speed_10m_max.get(n)?,
                sunrise: daily.sunrise.get(n).and_then(time),
                sunset: daily.sunset.get(n).and_then(time),
            })
        };
        let hours: Vec<Hour> = (0..hourly.time.len()).map(hour).collect::<Option<_>>()?;
        let days: Vec<Day> = (0..daily.time.len()).map(day).collect::<Option<_>>()?;
        let today = days.first()?.day;
        let now: DateTime = current.time.parse().ok()?;
        // This hour is still going on.
        let is_over = |hour: &Hour| (hour.day, hour.time.hour()) < (now.date(), now.hour());
        Some(Weather {
            place: town.name.clone(),
            zone,
            at,
            now: Now {
                sky: sky(current.weather_code),
                is_day: current.is_day == 1,
                degrees: current.temperature_2m,
                feels: current.apparent_temperature,
                humidity: current.relative_humidity_2m,
                wind: current.wind_speed_10m,
                wind_from: current.wind_direction_10m,
            },
            today: hours
                .iter()
                .filter(|hour| hour.day == today)
                .cloned()
                .collect(),
            hours: hours.into_iter().filter(|hour| !is_over(hour)).collect(),
            days,
        })
    }
}

/// The weather's own numbers for it, the same in every country.
fn sky(code: u8) -> Sky {
    match code {
        0 => Sky::Clear,
        1 | 2 => Sky::Partly,
        45 | 48 => Sky::Fog,
        51..=57 => Sky::Drizzle,
        61..=67 | 80..=82 => Sky::Rain,
        71..=77 | 85 | 86 => Sky::Snow,
        95..=99 => Sky::Storm,
        _ => Sky::Cloudy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::{date, time};

    const SAID: &str = r#"{
        "utc_offset_seconds": 32400, "timezone": "Asia/Tokyo",
        "current": {
            "time": "2026-12-25T14:15", "interval": 900, "temperature_2m": -1.5,
            "apparent_temperature": -6.0, "relative_humidity_2m": 80, "is_day": 1,
            "weather_code": 73, "wind_speed_10m": 21.4, "wind_direction_10m": 310
        },
        "hourly": {
            "time": ["2026-12-24T23:00", "2026-12-25T00:00", "2026-12-25T14:00", "2026-12-25T15:00",
                     "2026-12-26T00:00"],
            "temperature_2m": [-8, -7, -1.5, -2, -5], "weather_code": [0, 1, 73, 3, 95],
            "precipitation_probability": [0, 0, 90, null, 40], "is_day": [0, 0, 1, 0, 0],
            "precipitation": [0, 0, 1.2, null, 6.5], "wind_speed_10m": [3, 4, 21.4, 18, 30],
            "wind_direction_10m": [90, 100, 310, 300, 280]
        },
        "daily": {
            "time": ["2026-12-25"], "weather_code": [95], "temperature_2m_max": [1],
            "temperature_2m_min": [-7.2], "sunrise": ["2026-12-25T07:03"],
            "sunset": ["2026-12-25T16:07"], "precipitation_probability_max": [95],
            "wind_speed_10m_max": [30.1]
        }
    }"#;

    fn town() -> Town {
        Town {
            name: "Sapporo".into(),
            within: "Hokkaido, Japan".into(),
            north: 43.07,
            east: 141.35,
        }
    }

    #[test]
    fn a_forecast_is_read_on_the_towns_own_clock() {
        let said: Said = serde_json::from_str(SAID).unwrap();
        let weather = said.read(&town(), Timestamp::UNIX_EPOCH).unwrap();
        assert_eq!((weather.now.sky, weather.now.is_day), (Sky::Snow, true));
        assert_eq!(weather.hours[1].time, time(15, 0, 0, 0));
        assert_eq!(
            (weather.hours[1].sky, weather.hours[1].is_day),
            (Sky::Cloudy, false)
        );
        assert_eq!((weather.hours[0].rain, weather.hours[0].wind), (1.2, 21.4));
        assert_eq!(weather.hours[0].wind_from, weather.now.wind_from);
        assert_eq!(weather.days[0].day, date(2026, 12, 25));
        assert_eq!(weather.days[0].sunset, Some(time(16, 7, 0, 0)));
        assert_eq!(weather.days[0].sky, Sky::Storm);
    }

    #[test]
    fn all_of_today_is_there_and_what_comes_begins_with_this_hour() {
        let said: Said = serde_json::from_str(SAID).unwrap();
        let weather = said.read(&town(), Timestamp::UNIX_EPOCH).unwrap();
        let of = |hours: &[Hour]| -> Vec<_> {
            hours
                .iter()
                .map(|hour| (hour.day.day(), hour.time.hour()))
                .collect()
        };
        assert_eq!(of(&weather.today), [(25, 0), (25, 14), (25, 15)]);
        assert_eq!(of(&weather.hours), [(25, 14), (25, 15), (26, 0)]);
        assert_eq!(
            weather.clock(Timestamp::UNIX_EPOCH),
            date(1970, 1, 1).at(9, 0, 0, 0)
        );
        // The night before it was full.
        assert!((0.5..0.56).contains(&weather.days[0].moon.phase));
    }

    #[test]
    fn a_forecast_from_before_goes_and_its_town_stays() {
        let folder = tempfile::tempdir().unwrap();
        let file = file(folder.path());
        let before = serde_json::json!({ "town": town(), "weather": { "place": "Sapporo" } });
        std::fs::write(&file, before.to_string()).unwrap();
        let now = kept(&file).unwrap();
        assert_eq!((now.town, now.weather), (town(), None));
    }

    #[test]
    fn a_forecast_with_a_hole_in_it_is_none() {
        let mut said: Said = serde_json::from_str(SAID).unwrap();
        said.hourly.temperature_2m.pop();
        assert!(said.read(&town(), Timestamp::UNIX_EPOCH).is_none());
    }

    #[test]
    fn towns_say_where_they_are_and_none_are_none() {
        let said = r#"{"results": [{
            "id": 1, "name": "Paris", "latitude": 33.66, "longitude": -95.55,
            "admin1": "Texas", "country": "United States"
        }], "generationtime_ms": 0.5}"#;
        let found: Found = serde_json::from_str(said).unwrap();
        let town = found.results.into_iter().next().unwrap().town();
        assert_eq!(town.within, "Texas, United States");
        let none: Found = serde_json::from_str(r#"{"generationtime_ms": 0.5}"#).unwrap();
        assert!(none.results.is_empty());
    }

    #[test]
    fn another_town_forgets_the_forecast_of_the_one_before() {
        let folder = tempfile::tempdir().unwrap();
        let file = file(folder.path());
        let said: Said = serde_json::from_str(SAID).unwrap();
        let weather = said.read(&town(), Timestamp::UNIX_EPOCH);
        keep(
            &file,
            &Kept {
                town: town(),
                weather,
            },
        )
        .unwrap();
        assert!(kept(&file).unwrap().weather.is_some());
        let paris = Town {
            name: "Paris".into(),
            ..town()
        };
        pick(&file, paris).unwrap();
        let now = kept(&file).unwrap();
        assert_eq!((now.town.name.as_str(), now.weather), ("Paris", None));
        let nowhere = Town {
            north: 100.0,
            ..town()
        };
        assert!(pick(&file, nowhere).is_err());
        assert_eq!(kept(&file).unwrap().town.name, "Paris");
    }
}
