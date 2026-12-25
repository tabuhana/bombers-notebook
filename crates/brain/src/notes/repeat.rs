//! The days of something that repeats.

use std::ops::RangeInclusive;

use jiff::Span;
use jiff::civil::{Date, Weekday};
use shared::parts::Every;

/// The one with this number, counted from the first. The 31st is the last day of a month that
/// is shorter, and then it is the 31st again.
fn nth(first: Date, every: Every, n: i64) -> Option<Date> {
    let span = match every {
        Every::Day | Every::Weekday => Span::new().try_days(n),
        Every::Week => Span::new().try_weeks(n),
        Every::TwoWeeks => Span::new().try_weeks(n * 2),
        Every::Month => Span::new().try_months(n),
        Every::Year => Span::new().try_years(n),
    };
    first.checked_add(span.ok()?).ok()
}

pub fn between(one: Date, other: Date) -> i64 {
    other.duration_since(one).as_hours() / 24
}

/// All that are in these days, in order.
pub fn days(first: Date, every: Option<Every>, within: &RangeInclusive<Date>) -> Vec<Date> {
    let Some(every) = every else {
        return within
            .contains(&first)
            .then_some(first)
            .into_iter()
            .collect();
    };
    let far = between(first, *within.start()).max(0);
    // Never past the first one that is in it, since a month has at most 31 days.
    let start = match every {
        Every::Day | Every::Weekday => far,
        Every::Week => far / 7,
        Every::TwoWeeks => far / 14,
        Every::Month => far / 31,
        Every::Year => far / 366,
    };
    let days = (start..).map_while(|n| nth(first, every, n));
    let days = days.take_while(|day| day <= within.end());
    let is_on = |day: &Date| {
        let is_free = matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday);
        within.contains(day) && !(every == Every::Weekday && is_free)
    };
    days.filter(is_on).collect()
}

/// The first one after `day`.
pub fn after(first: Date, every: Every, day: Date) -> Option<Date> {
    let from = day.tomorrow().ok()?;
    // Two years have every kind in them.
    let to = nth(from, Every::Year, 2)?;
    days(first, Some(every), &(from..=to)).first().copied()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_month_that_is_too_short_has_its_last_day_and_the_next_is_right_again() {
        let first = date(2026, 1, 31);
        let year = date(2026, 2, 1)..=date(2026, 5, 31);
        let found = days(first, Some(Every::Month), &year);
        let right = [
            date(2026, 2, 28),
            date(2026, 3, 31),
            date(2026, 4, 30),
            date(2026, 5, 31),
        ];
        assert_eq!(found, right);
        let leap = date(2024, 2, 29);
        let years = date(2027, 1, 1)..=date(2028, 12, 31);
        let right = [date(2027, 2, 28), date(2028, 2, 29)];
        assert_eq!(days(leap, Some(Every::Year), &years), right);
    }

    #[test]
    fn the_days_are_the_same_wherever_one_begins_to_look() {
        let first = date(2026, 1, 5);
        for every in [
            Every::Day,
            Every::Weekday,
            Every::Week,
            Every::TwoWeeks,
            Every::Month,
            Every::Year,
        ] {
            let all = days(first, Some(every), &(first..=date(2031, 1, 1)));
            for from in [date(2025, 6, 1), date(2027, 2, 28), date(2030, 12, 30)] {
                let some = days(first, Some(every), &(from..=date(2031, 1, 1)));
                let right: Vec<Date> = all.iter().copied().filter(|day| *day >= from).collect();
                assert_eq!(some, right, "{every:?} from {from}");
            }
        }
    }

    #[test]
    fn one_that_doesnt_repeat_is_there_once_and_weekdays_have_no_weekend() {
        let day = date(2026, 1, 9);
        assert_eq!(days(day, None, &(day..=day)), [day]);
        assert!(days(day, None, &(date(2026, 1, 10)..=date(2026, 2, 1))).is_empty());
        assert_eq!(after(day, Every::Weekday, day), Some(date(2026, 1, 12)));
        assert_eq!(after(day, Every::Year, day), Some(date(2027, 1, 9)));
    }
}
