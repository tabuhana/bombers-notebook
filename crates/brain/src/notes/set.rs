//! How one thing of a part is kept in Termina: names with their values, or only a text. All of
//! it can be typed in `tatl` too, so what is read here can be anything.

use std::fmt::Display;
use std::str::FromStr;

use jiff::civil::{Date, Time};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use shared::parts::Unit;
use termina_core::Said;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Set {
    pub text: Option<String>,
    names: Vec<(String, Vec<String>)>,
}

/// One piece, with where it was found.
pub struct Of<'a> {
    pub set: &'a Set,
    /// The day it is about, if that was said, or else the day it was written, where that counts.
    pub day: Option<Date>,
    /// The names down to it.
    pub at: &'a [String],
    /// How many digits an amount of money has after the point.
    pub digits: u8,
    /// Of a weight that doesn't say.
    pub unit: Unit,
}

pub trait Keeps: Sized {
    const PATH: &'static [&'static str];
    /// All that it uses. Others are the user's own, and stay when it is changed.
    const NAMES: &'static [&'static str];

    fn read(of: &Of) -> Option<Self>;
    fn write(&self, digits: u8) -> (Set, Option<Date>);

    fn path(&self) -> Vec<String> {
        Self::PATH.iter().map(|name| (*name).into()).collect()
    }

    fn is_at(place: &[String]) -> bool {
        is_path(place, Self::PATH)
    }
}

/// As Termina sees names.
pub fn is_same(one: &str, other: &str) -> bool {
    one == other || termina_core::handle(one) == termina_core::handle(other)
}

pub fn is_path(place: &[String], path: &[&str]) -> bool {
    place.len() == path.len()
        && place
            .iter()
            .zip(path)
            .all(|(one, other)| is_same(one, other))
}

impl Set {
    pub fn text(text: impl Display) -> Self {
        Self {
            text: Some(text.to_string()),
            names: Vec::new(),
        }
    }

    pub fn of(said: &Said) -> Self {
        match said {
            Said::Text(text) => Self::text(text),
            Said::Details(names) => Self {
                text: None,
                names: names.clone(),
            },
        }
    }

    pub fn all(&self, name: &str) -> &[String] {
        let mut names = self.names.iter();
        let found = names.find(|(one, _)| one.eq_ignore_ascii_case(name));
        found.map_or(&[], |(_, values)| values)
    }

    pub fn one(&self, name: &str) -> Option<&str> {
        self.all(name).first().map(String::as_str)
    }

    pub fn own(&self, name: &str) -> Option<String> {
        self.one(name).map(Into::into)
    }

    /// What it is called: a line typed in `tatl` is only that.
    pub fn name(&self, name: &str) -> Option<String> {
        self.own(name).or_else(|| self.text.clone())
    }

    pub fn has_only(&self, names: &[&str]) -> bool {
        let is_one = |name: &String| names.iter().any(|one| one.eq_ignore_ascii_case(name));
        self.text.is_none() && !self.names.is_empty() && self.names.iter().all(|(n, _)| is_one(n))
    }

    pub fn read<T: FromStr>(&self, name: &str) -> Option<T> {
        self.one(name)?.trim().parse().ok()
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        number(self.one(name)?)
    }

    pub fn choice<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let word = self.one(name)?.trim().to_lowercase();
        serde_json::from_value(Value::String(word)).ok()
    }

    /// Termina keeps no empty value, so there is nothing then.
    pub fn put(mut self, name: &str, value: impl Display) -> Self {
        let value = value.to_string().trim().to_owned();
        self.names
            .retain(|(one, _)| !one.eq_ignore_ascii_case(name));
        if !value.is_empty() {
            self.names.push((name.into(), vec![value]));
        }
        self
    }

    pub fn maybe(self, name: &str, value: Option<impl Display>) -> Self {
        match value {
            Some(value) => self.put(name, value),
            None => self,
        }
    }

    pub fn put_all(mut self, name: &str, values: impl IntoIterator<Item = impl Display>) -> Self {
        let values = values.into_iter().map(|value| value.to_string());
        let values: Vec<String> = values.filter(|value| !value.trim().is_empty()).collect();
        if !values.is_empty() {
            self.names.push((name.into(), values));
        }
        self
    }

    pub fn choose(self, name: &str, value: Option<impl Serialize>) -> Self {
        let word = value.and_then(|value| serde_json::to_value(value).ok());
        self.maybe(name, word.as_ref().and_then(Value::as_str))
    }

    /// The user's own names from before go along.
    pub fn with_rest(mut self, before: &Self, known: &[&str]) -> Self {
        if self.text.is_none() {
            let is_known = |name: &str| known.iter().any(|one| one.eq_ignore_ascii_case(name));
            let rest = before.names.iter().filter(|(name, _)| !is_known(name));
            self.names.extend(rest.cloned());
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && self.text.as_ref().is_none_or(|text| text.trim().is_empty())
    }

    pub fn said(self) -> Said {
        match self.text {
            Some(text) => Said::Text(text),
            None => Said::Details(self.names),
        }
    }

    /// As one line.
    pub fn line(&self) -> String {
        match &self.text {
            Some(text) => text.clone(),
            None => {
                let names = self.names.iter();
                let names = names.map(|(name, values)| format!("{name} {}", values.join(", ")));
                names.collect::<Vec<_>>().join("  ")
            }
        }
    }
}

/// With a point or a comma.
pub fn number(text: &str) -> Option<f64> {
    let number: f64 = text.trim().replace(',', ".").parse().ok()?;
    number.is_finite().then_some(number)
}

pub fn clock(time: Time) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

/// `14:30`, `9.05` or `9`, up to 24 hours.
pub fn time(text: &str) -> Option<Time> {
    let text = text.trim();
    let (hour, minute) = text.split_once([':', '.']).unwrap_or((text, "0"));
    let is_right = (1..=2).contains(&hour.len()) && (1..=2).contains(&minute.len());
    let read = |part: &str| part.parse::<i8>().ok().filter(|_| is_right);
    Time::new(read(hour)?, read(minute)?, 0, 0).ok()
}

#[cfg(test)]
mod tests {
    use jiff::civil::time as at;
    use shared::parts::Every;

    use super::*;

    #[test]
    fn what_is_written_is_read_and_the_users_own_names_stay() {
        let before = Said::Details(vec![
            ("name".into(), vec!["Dentist".into()]),
            ("who".into(), vec!["Anna".into(), "Ben".into()]),
        ]);
        let new = Set::default()
            .put("name", " Doctor ")
            .put("place", "")
            .maybe("note", None::<String>)
            .choose("every", Some(Every::TwoWeeks))
            .with_rest(&Set::of(&before), &["name", "every"]);
        assert_eq!(new.one("NAME"), Some("Doctor"));
        assert_eq!(new.one("place"), None);
        assert_eq!(new.choice("every"), Some(Every::TwoWeeks));
        assert_eq!(new.all("who"), ["Anna", "Ben"]);
        assert_eq!(Set::of(&new.clone().said()), new);
    }

    #[test]
    fn times_and_numbers_are_read_as_people_type_them() {
        assert_eq!(time("14:30"), Some(at(14, 30, 0, 0)));
        assert_eq!(time("9.05"), Some(at(9, 5, 0, 0)));
        assert_eq!(time("9"), Some(at(9, 0, 0, 0)));
        for wrong in ["25:00", "", "12:99", "123", "a:b", "-1"] {
            assert_eq!(time(wrong), None, "{wrong}");
        }
        assert_eq!(clock(at(9, 5, 0, 0)), "09:05");
        assert_eq!(
            (number("72,5"), number("NaN"), number("x")),
            (Some(72.5), None, None)
        );
    }
}
