//! What the user had chosen in the old Bombers that is a setting here. What they chose here stays.

use std::collections::BTreeSet;

use shared::Home;
use shared::see::Town;

use super::kept::{Old, Row};
use super::parts::{Is, Over};
use shared::Value;

use crate::settings::{self, Settings};
use crate::weather;

/// What the town goes by among the settings, for `Here`.
const TOWN: &str = "weather-place";
const LENGTHS: [(&str, &str); 3] = [
    ("focusMin", settings::FOCUS),
    ("shortMin", settings::BREAK),
    ("longMin", settings::LONG_BREAK),
];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chosen {
    pub town: Option<Town>,
    pub settings: Vec<(&'static str, Value)>,
}

/// What the user has chosen here already.
#[derive(Debug, Default)]
pub struct Here(BTreeSet<&'static str>);

impl Here {
    pub fn of(home: &Home) -> Self {
        let mut here = BTreeSet::new();
        if weather::file(&home.folder).exists() {
            here.insert(TOWN);
        }
        // When they can't be read, nothing is put in them.
        let all = settings::ALL.iter().map(|setting| setting.id);
        match Settings::open(&home.folder) {
            Ok(settings) => here.extend(all.filter(|id| settings.is_chosen(id))),
            Err(_) => here.extend(all),
        }
        Self(here)
    }
}

pub fn all(old: &Old, here: &Here, over: &mut Over) -> Chosen {
    const THERE: &str = "you have chosen it here already";
    let mut chosen = Chosen::default();
    let weather = old.app("weather");
    let active = weather.settings.get("active").and_then(|id| id.as_str());
    let is_active = |row: &&Row| [Some(row.id.as_str()), row.text("old_id")].contains(&active);
    let shown = weather
        .there("place")
        .find(|row| active.is_some() && is_active(row))
        .or_else(|| weather.there("place").next());
    for row in weather.there("place") {
        const WHAT: &str = "weather places";
        if shown.is_none_or(|shown| !std::ptr::eq(shown, row)) {
            over.not(WHAT, "the weather is of one place, and this wasn't the one");
        } else if here.0.contains(TOWN) {
            over.not(WHAT, THERE);
        } else if let Some(town) = town(row) {
            chosen.town = Some(town);
            over.puts(vec!["weather/shown".into()], WHAT, Is::Elsewhere);
        } else {
            over.not(WHAT, "it doesn't say where it is");
        }
    }

    let mut puts = |id: &'static str, what: &'static str, value: Value| {
        let Some(setting) = settings::find(id).filter(|setting| setting.fits(&value)) else {
            return over.not(what, "it can't be that here");
        };
        if here.0.contains(id) {
            over.not(what, THERE);
        } else {
            chosen.settings.push((setting.id, value));
            over.puts(vec![format!("settings/{id}")], what, Is::Elsewhere);
        }
    };
    let timer = &old.app("pomodoro").settings;
    for (name, id) in LENGTHS {
        if let Some(minutes) = timer.get(name).and_then(|minutes| minutes.as_f64()) {
            puts(id, "timer lengths", Value::Number(minutes));
        }
    }
    let units = |name: &str| weather.settings.get("units")?.get(name)?.as_str();
    let word = |is: bool, one: &str, other: &str| Value::Word(if is { one } else { other }.into());
    const UNITS: &str = "weather units";
    if let Some(unit) = units("temp") {
        let value = word(unit == "f", settings::FAHRENHEIT, settings::CELSIUS);
        puts(settings::DEGREES, UNITS, value);
    }
    if let Some(unit) = units("wind") {
        let value = word(unit == "mph", settings::MILES, settings::KILOMETRES);
        puts(settings::DISTANCE, UNITS, value);
    }
    if let Some(unit) = units("clock") {
        let value = word(unit == "12", settings::TWELVE, settings::ALL_DAY);
        puts(settings::HOURS, UNITS, value);
    }
    // It began with kilos, so only pounds were picked.
    let weight = old.app("workout").settings.get("unit");
    if weight.and_then(|unit| unit.as_str()) == Some("lb") {
        puts(settings::WEIGHT, "weight unit", Value::Word("lb".into()));
    }
    chosen
}

fn town(row: &Row) -> Option<Town> {
    let within: Vec<&str> = ["admin", "country"]
        .into_iter()
        .filter_map(|name| row.text(name))
        .collect();
    let town = Town {
        name: row.own("name")?,
        within: within.join(", "),
        north: row.number("lat")?,
        east: row.number("lon")?,
    };
    town.is_a_place().then_some(town)
}
