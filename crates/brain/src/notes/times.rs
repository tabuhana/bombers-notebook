//! Reminders, and places with a clock of their own.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use shared::parts::{Kept, Place, Reminder};

use super::repeat;
use super::set::{Keeps, Of, Set, clock, time};

impl Keeps for Reminder {
    const PATH: &'static [&'static str] = &["clock", "reminders"];
    const NAMES: &'static [&'static str] = &["name", "time", "every"];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            name: of.set.name("name")?,
            day: of.day?,
            time: of.set.one("time").and_then(time)?,
            every: of.set.choice("every"),
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("name", &self.name)
            .put("time", clock(self.time))
            .choose("every", self.every);
        (set, Some(self.day))
    }
}

impl Keeps for Place {
    const PATH: &'static [&'static str] = &["clock", "places"];
    const NAMES: &'static [&'static str] = &["name", "zone"];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            name: of.set.name("name")?,
            zone: of.set.own("zone").filter(|zone| is_zone(zone))?,
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("name", &self.name)
            .put("zone", &self.zone);
        (set, None)
    }
}

pub fn is_zone(zone: &str) -> bool {
    TimeZone::get(zone).is_ok()
}

/// When it rings, after one time and up to another. An hour that a change of the clocks leaves
/// out is the one after it.
fn rings(
    reminder: &Reminder,
    after: Timestamp,
    until: Timestamp,
    zone: &TimeZone,
) -> Vec<Timestamp> {
    // A day more on both sides, since a day somewhere else is another one here.
    let from = zone.to_datetime(after).date();
    let from = from.checked_sub(1.day()).unwrap_or(from);
    let to = zone.to_datetime(until).date();
    let days = repeat::days(reminder.day, reminder.every, &(from..=to)).into_iter();
    let times = days.filter_map(|day| {
        let at = day.to_datetime(reminder.time);
        Some(zone.to_ambiguous_zoned(at).compatible().ok()?.timestamp())
    });
    times.filter(|at| *at > after && *at <= until).collect()
}

/// All that rang in that time, in turn.
pub fn rang(
    reminders: &[Kept<Reminder>],
    after: Timestamp,
    until: Timestamp,
    zone: &TimeZone,
) -> Vec<(Timestamp, String)> {
    let all = reminders.iter().flat_map(|reminder| {
        let rang = rings(&reminder.is, after, until, zone);
        // A PC that was off for a month needn't hear of every day.
        let last = rang.last().copied();
        last.map(|at| (at, reminder.is.name.clone()))
    });
    let mut all: Vec<_> = all.collect();
    all.sort();
    all
}

/// The first that comes, within two years.
pub fn next(reminders: &[Kept<Reminder>], after: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
    let today = zone.to_datetime(after).date();
    let from = today.checked_sub(1.day()).ok()?;
    let next = reminders.iter().filter_map(|Kept { is, .. }| {
        let mut day = match is.every {
            Some(every) => repeat::after(is.day, every, from),
            None => Some(is.day),
        };
        while let Some(on) = day {
            let on_time = zone
                .to_ambiguous_zoned(on.to_datetime(is.time))
                .compatible();
            let at = on_time.ok()?.timestamp();
            if at > after {
                return Some(at);
            }
            day = is.every.and_then(|every| repeat::after(is.day, every, on));
        }
        None
    });
    next.min()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use shared::parts::Every;

    use super::*;

    fn reminder(day: Date, at: &str, every: Option<Every>) -> Kept<Reminder> {
        Kept {
            id: "a".into(),
            is: Reminder {
                name: format!("at {at}"),
                day,
                time: time(at).unwrap(),
                every,
            },
        }
    }

    #[test]
    fn what_was_missed_is_heard_once_and_the_next_is_known() {
        let zone = TimeZone::get("Europe/Berlin").unwrap();
        let at = |day: i8, hour: i8| {
            let at = date(2026, 1, day).at(hour, 0, 0, 0);
            at.to_zoned(zone.clone()).unwrap().timestamp()
        };
        let first = date(2026, 1, 1);
        let all = [
            reminder(first, "18:00", Some(Every::Day)),
            reminder(date(2026, 1, 4), "09:00", None),
        ];
        let rang = rang(&all, at(1, 19), at(5, 12), &zone);
        let right = [
            (at(4, 9), "at 09:00".to_owned()),
            (at(4, 18), "at 18:00".to_owned()),
        ];
        assert_eq!(rang, right);
        assert_eq!(next(&all, at(3, 18), &zone), Some(at(4, 9)));
        assert_eq!(next(&all, at(4, 18), &zone), Some(at(5, 18)));
        assert_eq!(next(&all[1..], at(4, 9), &zone), None);
        assert!(super::rang(&all, at(4, 18), at(5, 17), &zone).is_empty());
    }

    #[test]
    fn an_hour_that_isnt_there_is_the_one_after() {
        // In Berlin there was no 2:30 that night.
        let zone = TimeZone::get("Europe/Berlin").unwrap();
        let all = [reminder(date(2026, 3, 29), "02:30", None)];
        let before = date(2026, 3, 29)
            .at(0, 0, 0, 0)
            .to_zoned(zone.clone())
            .unwrap();
        let next = next(&all, before.timestamp(), &zone).unwrap();
        assert_eq!(zone.to_datetime(next).hour(), 3);
    }
}
