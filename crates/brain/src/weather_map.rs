//! The rain around the town, for the next day. It is of the same forecast as the rest, so nobody
//! else hears of the town. Every point counts as a question there, and only so many are free, so
//! there are few, and one map is good for an hour.

use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::DateTime;
use serde::{Deserialize, Serialize};
use shared::see::{Town, WeatherMap};
use tokio::time::sleep;

use crate::outlines::{self, Within};
use crate::weather::{self, Trouble};

const ACROSS: usize = 16;
const DOWN: usize = 10;
/// Kilometres between two points.
const APART: f64 = 33.0;
/// Of one degree towards the north.
const DEGREE: f64 = 111.2;
/// Closer to a pole a map like this makes no sense any more.
const FARTHEST: f64 = 80.0;
const HOURS: &str = "24";
const GOOD_FOR: Duration = Duration::from_hours(1);
const LOOKS_EVERY: Duration = Duration::from_mins(1);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    town: Town,
    map: WeatherMap,
}

fn file(home: &Path) -> PathBuf {
    home.join("weather-map.json")
}

/// Says it at once and whenever there is a newer one, until it is stopped.
pub async fn keep_up(home: PathBuf, say: impl Fn(Result<WeatherMap, Trouble>)) {
    let town = match weather::town(&weather::file(&home)) {
        Ok(town) => town,
        Err(why) => return say(Err(why)),
    };
    let file = file(&home);
    let kept = std::fs::read(&file).ok();
    let kept = kept.and_then(|kept| serde_json::from_slice::<Kept>(&kept).ok());
    let mut map = kept.filter(|kept| kept.town == town).map(|kept| kept.map);
    if let Some(map) = &map {
        say(Ok(map.clone()));
    }
    let mut is_silent = map.is_none();
    loop {
        if !map
            .as_ref()
            .is_some_and(|map| weather::is_good(map.at, GOOD_FOR))
        {
            match ask(&town).await {
                Ok(new) => {
                    is_silent = false;
                    say(Ok(new.clone()));
                    let town = town.clone();
                    if let Ok(kept) = serde_json::to_vec(&Kept {
                        town,
                        map: new.clone(),
                    }) {
                        // Then it is asked for again the next time.
                        let _ = std::fs::write(&file, kept);
                    }
                    map = Some(new);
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

/// How far apart its rows and its columns are, in degrees.
fn steps(town: &Town) -> (f64, f64) {
    let north = town.north.clamp(-FARTHEST, FARTHEST);
    let row = APART / DEGREE;
    (row, row / north.to_radians().cos())
}

/// From the top left, row by row.
fn points(town: &Town) -> Vec<(f64, f64)> {
    let (row, column) = steps(town);
    let middle = |of: usize| (of - 1) as f64 / 2.0;
    let north = town.north.clamp(-FARTHEST, FARTHEST);
    let all = (0..DOWN).flat_map(|down| (0..ACROSS).map(move |across| (down, across)));
    all.map(|(down, across)| {
        let north = north + (middle(DOWN) - down as f64) * row;
        let east = town.east + (across as f64 - middle(ACROSS)) * column;
        (north, east)
    })
    .collect()
}

async fn ask(town: &Town) -> Result<WeatherMap, Trouble> {
    let points = points(town);
    let each = |one: fn(&(f64, f64)) -> f64| {
        let all: Vec<String> = points.iter().map(|at| format!("{:.3}", one(at))).collect();
        all.join(",")
    };
    let north = each(|at| at.0);
    // Past the date line it starts again on the other side.
    let east = each(|at| (at.1 + 180.0).rem_euclid(360.0) - 180.0);
    let asked = [
        ("latitude", north.as_str()),
        ("longitude", east.as_str()),
        ("hourly", "precipitation"),
        ("forecast_hours", HOURS),
        // As one clock for all of them.
        ("timezone", "GMT"),
    ];
    let said: Vec<Said> = weather::ask(weather::FORECAST, &asked).await?;
    read(town, &said, Timestamp::now()).ok_or_else(|| weather::NO_ANSWER.into())
}

#[derive(Deserialize)]
struct Said {
    hourly: Hourly,
}

#[derive(Deserialize)]
struct Hourly {
    time: Vec<String>,
    precipitation: Vec<Option<f64>>,
}

/// None when a part of it is missing.
fn read(town: &Town, said: &[Said], at: Timestamp) -> Option<WeatherMap> {
    if said.len() != ACROSS * DOWN {
        return None;
    }
    let time = |time: &String| {
        let time: DateTime = time.parse().ok()?;
        Some(time.in_tz("UTC").ok()?.timestamp())
    };
    let hours: Option<Vec<Timestamp>> = said[0].hourly.time.iter().map(time).collect();
    let hours = hours.filter(|hours| !hours.is_empty())?;
    let rain = (0..hours.len()).map(|hour| {
        let of = |one: &Said| Some(one.hourly.precipitation.get(hour)?.unwrap_or(0.0) as f32);
        said.iter().map(of).collect::<Option<Vec<f32>>>()
    });
    let points = points(town);
    let (first, last) = (points.first()?, points.last()?);
    let lines = outlines::within(Within {
        north: first.0,
        south: last.0,
        west: first.1,
        east: last.1,
    });
    Some(WeatherMap {
        town: town.clone(),
        at,
        across: ACROSS,
        north: first.0,
        south: last.0,
        west: first.1,
        east: last.1,
        rain: rain.collect::<Option<_>>()?,
        lines,
        hours,
    })
}

#[cfg(test)]
mod tests {
    use shared::see::OutlineOf;

    use super::*;

    fn town(north: f64, east: f64) -> Town {
        Town {
            name: "Suva".into(),
            within: "Fiji".into(),
            north,
            east,
        }
    }

    fn said(rain: &[Option<f64>]) -> Vec<Said> {
        let one = |n: usize| Said {
            hourly: Hourly {
                time: vec!["2026-12-25T14:00".into(), "2026-12-25T15:00".into()],
                precipitation: if n == 17 {
                    rain.to_vec()
                } else {
                    vec![Some(0.0); 2]
                },
            },
        };
        (0..ACROSS * DOWN).map(one).collect()
    }

    #[test]
    fn the_town_is_in_the_middle_and_the_points_are_as_far_apart_everywhere() {
        for at in [town(0.0, 10.0), town(60.0, 10.0), town(-18.1, 178.4)] {
            let points = points(&at);
            assert_eq!(points.len(), 160);
            let (first, last) = (points[0], points[159]);
            assert!(((first.0 + last.0) / 2.0 - at.north).abs() < 1e-9);
            assert!(((first.1 + last.1) / 2.0 - at.east).abs() < 1e-9);
            assert!(first.0 > last.0 && first.1 < last.1);
            let wide = (points[1].1 - first.1) * DEGREE * at.north.to_radians().cos();
            assert!((wide - APART).abs() < 1e-6);
        }
    }

    #[test]
    fn the_rain_is_read_for_every_hour_or_not_at_all() {
        let at = town(-18.1, 178.4);
        let map = read(&at, &said(&[Some(2.5), None]), Timestamp::UNIX_EPOCH).unwrap();
        assert_eq!((map.hours.len(), map.rain.len(), map.across), (2, 2, 16));
        assert_eq!(
            (map.rain[0][17], map.rain[0][16], map.rain[1][17]),
            (2.5, 0.0, 0.0)
        );
        assert_eq!(map.hours[0].to_string(), "2026-12-25T14:00:00Z");
        assert!(map.east > 180.0, "it goes on past the date line");
        assert!(map.lines.iter().any(|line| line.of == OutlineOf::Shore));
        assert!(read(&at, &said(&[Some(1.0)]), Timestamp::UNIX_EPOCH).is_none());
        assert!(read(&at, &said(&[None, None])[1..], Timestamp::UNIX_EPOCH).is_none());
    }
}
