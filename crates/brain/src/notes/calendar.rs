//! Events and to-dos.

use std::ops::RangeInclusive;

use jiff::civil::Date;
use shared::parts::{Event, OnDay, Todo};

use super::repeat;
use super::set::{Keeps, Of, Set, clock, time};

/// Apart, since the day of one that repeats is only its first.
const REPEATING: &[&str] = &["calendar", "repeating"];

impl Keeps for Event {
    const PATH: &'static [&'static str] = &["calendar", "events"];
    const NAMES: &'static [&'static str] = &[
        "name", "time", "until", "last", "place", "colour", "every", "ends", "not",
    ];

    fn read(of: &Of) -> Option<Self> {
        let set = of.set;
        Some(Self {
            name: set.name("name")?,
            day: of.day?,
            time: set.one("time").and_then(time),
            until: set.one("until").and_then(time),
            last_day: set.read("last"),
            place: set.own("place"),
            colour: set.read("colour"),
            every: set.choice("every"),
            ends: set.read("ends"),
            skips: set
                .all("not")
                .iter()
                .filter_map(|day| day.parse().ok())
                .collect(),
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("name", &self.name)
            .maybe("time", self.time.map(clock))
            .maybe("until", self.until.map(clock))
            .maybe("last", self.last_day.filter(|last| *last > self.day))
            .maybe("place", self.place.as_ref())
            .maybe("colour", self.colour)
            .choose("every", self.every)
            .maybe("ends", self.ends)
            .put_all("not", &self.skips);
        (set, Some(self.day))
    }

    fn path(&self) -> Vec<String> {
        let path = if self.every.is_some() {
            REPEATING
        } else {
            Self::PATH
        };
        path.iter().map(|name| (*name).into()).collect()
    }

    fn is_at(place: &[String]) -> bool {
        super::set::is_path(place, Self::PATH) || super::set::is_path(place, REPEATING)
    }
}

impl Keeps for Todo {
    const PATH: &'static [&'static str] = &["calendar", "to-do"];
    const NAMES: &'static [&'static str] = &["name", "list", "done"];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            name: of.set.name("name")?,
            list: of.set.own("list"),
            by: of.day,
            done: of.set.read("done"),
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("name", &self.name)
            .maybe("list", self.list.as_ref())
            .maybe("done", self.done);
        (set, self.by)
    }
}

/// Each day an event is on, among these.
pub fn on(id: &str, event: &Event, within: &RangeInclusive<Date>) -> Vec<OnDay<Event>> {
    let long = event
        .last_day
        .map_or(0, |last| repeat::between(event.day, last).max(0));
    let back = jiff::Span::new().try_days(long).ok();
    let from = back.and_then(|back| within.start().checked_sub(back).ok());
    let begins = from.unwrap_or(*within.start())..=*within.end();
    let begins = repeat::days(event.day, event.every, &begins).into_iter();
    let begins = begins
        .filter(|day| !event.skips.contains(day) && event.ends.is_none_or(|ends| *day <= ends));
    let days = begins.flat_map(|day| {
        let long = usize::try_from(long).unwrap_or(0);
        std::iter::successors(Some(day), |day| day.tomorrow().ok()).take(long + 1)
    });
    days.filter(|day| within.contains(day))
        .map(|day| OnDay {
            day,
            id: id.into(),
            is: event.clone(),
        })
        .collect()
}

pub fn is_shown(todo: &Todo, within: &RangeInclusive<Date>) -> bool {
    todo.done.is_none_or(|done| within.contains(&done))
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use shared::parts::Every;

    use super::*;

    fn read<T: Keeps>(set: &Set, day: Option<Date>) -> T {
        let of = Of {
            set,
            day,
            at: &[],
            digits: 2,
            unit: shared::parts::Unit::Kg,
        };
        T::read(&of).unwrap()
    }

    #[test]
    fn an_event_is_what_it_was_and_a_line_from_tatl_is_one_too() {
        let day = date(2026, 1, 5);
        let event = Event {
            name: "Dentist".into(),
            day,
            time: time("14:30"),
            until: time("15:00"),
            last_day: None,
            place: Some("Main street 5".into()),
            colour: "#ff8800".parse().ok(),
            every: Some(Every::Month),
            ends: Some(date(2026, 12, 31)),
            skips: vec![date(2026, 2, 5), date(2026, 3, 5)],
        };
        let (set, day) = event.write(2);
        assert_eq!(read::<Event>(&set, day), event);
        assert_eq!(event.path(), ["calendar", "repeating"]);
        let typed: Event = read(&Set::text("Party"), day);
        assert_eq!(
            (typed.name.as_str(), typed.time, typed.every),
            ("Party", None, None)
        );
    }

    #[test]
    fn a_skipped_day_the_end_and_several_days_all_count() {
        let mut event: Event = read(&Set::text("Trip"), Some(date(2026, 1, 1)));
        let month = date(2026, 1, 1)..=date(2026, 1, 31);
        event.every = Some(Every::Week);
        event.skips = vec![date(2026, 1, 8)];
        event.ends = Some(date(2026, 1, 22));
        let days = |event: &Event, within| -> Vec<i8> {
            on("a", event, within)
                .iter()
                .map(|one| one.day.day())
                .collect()
        };
        assert_eq!(days(&event, &month), [1, 15, 22]);
        let mut trip: Event = read(&Set::text("Trip"), Some(date(2025, 12, 30)));
        trip.last_day = Some(date(2026, 1, 2));
        assert_eq!(days(&trip, &month), [1, 2]);
    }
}
