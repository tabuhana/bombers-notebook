//! Habits: each is a section, with what was done of it on which day.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use jiff::civil::Date;
use shared::parts::{Aim, Habit, HabitDay, HabitDays, Kept, Steps};

use super::repeat;
use super::set::{Set, number};

pub const PATH: &str = "habits";
pub const NAMES: &[&str] = &["colour", "unit"];
const DONE: &str = "done";

/// How strong the square is of a day that wasn't met.
const NOT_MET: f64 = 0.25;

/// One piece in a habit's section.
pub enum Is {
    /// How it looks.
    Look {
        colour: Option<shared::Colour>,
        unit: Option<String>,
    },
    Aim(Aim),
    Tick(f64),
}

pub fn read(set: &Set, day: Date, habit: &str) -> Option<Is> {
    if let Some(text) = &set.text {
        let is_done = ["done", "yes", "x"].contains(&text.trim().to_lowercase().as_str());
        return if is_done { Some(1.0) } else { number(text) }.map(Is::Tick);
    }
    if set.has_only(NAMES) {
        return Some(Is::Look {
            colour: set.read("colour"),
            unit: set.own("unit"),
        });
    }
    let is_most = set.one("limit").is_some();
    let amount = set.number(if is_most { "limit" } else { "goal" })?;
    let steps = || {
        Some(Steps {
            to: set.number("to")?,
            by: set.number("by").unwrap_or(1.0),
            every: set.read("every").unwrap_or(1),
        })
    };
    Some(Is::Aim(Aim {
        habit: habit.into(),
        from: day,
        amount,
        is_most,
        steps: steps().filter(|steps| steps.by > 0.0 && steps.every > 0),
    }))
}

/// None when there is nothing to keep about how it looks.
pub fn look(habit: &Habit) -> Option<Set> {
    let set = Set::default()
        .maybe("colour", habit.colour)
        .maybe("unit", habit.unit.as_ref());
    (!set.is_empty()).then_some(set)
}

pub fn aim(aim: &Aim) -> Set {
    let set = Set::default().put(if aim.is_most { "limit" } else { "goal" }, aim.amount);
    match &aim.steps {
        Some(steps) => set
            .put("to", steps.to)
            .put("by", steps.by)
            .put("every", steps.every),
        None => set,
    }
}

pub fn tick(count: f64, is_counted: bool) -> Set {
    if count == 1.0 && !is_counted {
        Set::text(DONE)
    } else {
        Set::text(count)
    }
}

/// How much there should be on that day.
fn amount_on(aim: &Aim, day: Date) -> f64 {
    let Some(steps) = &aim.steps else {
        return aim.amount;
    };
    let days = repeat::between(aim.from, day).max(0);
    let far = (days / i64::from(steps.every.max(1))) as f64 * steps.by;
    if steps.to < aim.amount {
        (aim.amount - far).max(steps.to)
    } else {
        (aim.amount + far).min(steps.to)
    }
}

fn judge(day: Date, count: f64, aims: &[Kept<Aim>]) -> HabitDay {
    let aim = aims.iter().rev().find(|aim| aim.is.from <= day);
    let (share, is_met) = match aim {
        None => (if count > 0.0 { 1.0 } else { 0.0 }, count > 0.0),
        Some(Kept { is, .. }) => {
            let amount = amount_on(is, day);
            if is.is_most {
                let is_met = count <= amount;
                (if is_met { 1.0 } else { NOT_MET }, is_met)
            } else if amount <= 0.0 {
                (1.0, true)
            } else {
                ((count / amount).clamp(0.0, 1.0), count >= amount)
            }
        }
    };
    HabitDay {
        day,
        count,
        share,
        is_met,
    }
}

/// `all` is everything that was ever said of it, since a run can have begun long ago.
pub fn days(
    habit: Kept<Habit>,
    mut aims: Vec<Kept<Aim>>,
    all: &[(Date, f64)],
    within: &RangeInclusive<Date>,
    today: Date,
) -> HabitDays {
    aims.sort_by_key(|aim| aim.is.from);
    let mut counts: BTreeMap<Date, f64> = BTreeMap::new();
    for (day, count) in all {
        *counts.entry(*day).or_default() += count;
    }
    let days: Vec<HabitDay> = counts
        .into_iter()
        .map(|(day, count)| judge(day, count, &aims))
        .collect();
    let met: BTreeSet<Date> = days
        .iter()
        .filter(|day| day.is_met)
        .map(|day| day.day)
        .collect();
    HabitDays {
        habit,
        aims,
        streak: streak(&met, today),
        best_streak: best_streak(&met),
        kept: met.len() as u32,
        days: days
            .into_iter()
            .filter(|day| within.contains(&day.day))
            .collect(),
    }
}

/// Today can still come, so it doesn't end it.
fn streak(met: &BTreeSet<Date>, today: Date) -> u32 {
    let yesterday = today.yesterday().ok();
    let last = [Some(today), yesterday].into_iter().flatten();
    let last = last.into_iter().find(|day| met.contains(day));
    let run = std::iter::successors(last, |day| day.yesterday().ok());
    run.take_while(|day| met.contains(day)).count() as u32
}

fn best_streak(met: &BTreeSet<Date>) -> u32 {
    let (mut best, mut run, mut before) = (0, 0, None);
    for day in met {
        let is_next = before.is_some_and(|before: Date| before.tomorrow().ok() == Some(*day));
        run = if is_next { run + 1 } else { 1 };
        best = best.max(run);
        before = Some(*day);
    }
    best
}

/// All of them together. A habit that hadn't begun yet doesn't count on that day.
pub fn total(habits: &[HabitDays]) -> Vec<HabitDay> {
    let began: Vec<Option<Date>> = habits
        .iter()
        .map(|habit| {
            let aim = habit.aims.first().map(|aim| aim.is.from);
            let day = habit.days.first().map(|day| day.day);
            [aim, day].into_iter().flatten().min()
        })
        .collect();
    let mut days: BTreeMap<Date, (f64, u32)> = BTreeMap::new();
    for day in habits.iter().flat_map(|habit| &habit.days) {
        let (share, met) = days.entry(day.day).or_default();
        *share += day.share;
        *met += u32::from(day.is_met);
    }
    days.into_iter()
        .map(|(day, (share, met))| {
            let there = began
                .iter()
                .flatten()
                .filter(|began| **began <= day)
                .count()
                .max(1);
            HabitDay {
                day,
                count: f64::from(met),
                share: (share / there as f64).min(1.0),
                is_met: met as usize >= there,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn habit() -> Kept<Habit> {
        Kept {
            id: "run".into(),
            is: Habit {
                name: "Run".into(),
                colour: None,
                unit: None,
            },
        }
    }

    fn aims(all: Vec<Aim>) -> Vec<Kept<Aim>> {
        let kept = |is| Kept {
            id: "aim".into(),
            is,
        };
        all.into_iter().map(kept).collect()
    }

    fn aim_from(day: i8, amount: f64, is_most: bool, steps: Option<Steps>) -> Aim {
        Aim {
            habit: "run".into(),
            from: date(2026, 1, day),
            amount,
            is_most,
            steps,
        }
    }

    const JANUARY: RangeInclusive<Date> = date(2026, 1, 1)..=date(2026, 1, 31);

    #[test]
    fn a_run_goes_on_until_yesterday_was_missed() {
        let on = |days: &[i8]| -> Vec<(Date, f64)> {
            days.iter().map(|day| (date(2026, 1, *day), 1.0)).collect()
        };
        let streaks = |days: &[i8], today: i8| {
            let days = self::days(
                habit(),
                Vec::new(),
                &on(days),
                &JANUARY,
                date(2026, 1, today),
            );
            (days.streak, days.best_streak)
        };
        assert_eq!(streaks(&[1, 2, 3, 4, 7, 8], 9), (2, 4));
        assert_eq!(streaks(&[1, 2, 3, 4, 7, 8], 8), (2, 4));
        assert_eq!(streaks(&[1, 2, 3, 4, 7, 8], 10), (0, 4));
        assert_eq!(streaks(&[], 10), (0, 0));
    }

    #[test]
    fn a_new_aim_leaves_the_days_before_it_as_they_were() {
        let aims = aims(vec![
            aim_from(10, 8.0, false, None),
            aim_from(1, 4.0, false, None),
        ]);
        let all = [
            (date(2026, 1, 5), 2.0),
            (date(2026, 1, 5), 2.0),
            (date(2026, 1, 12), 4.0),
        ];
        let days = days(habit(), aims, &all, &JANUARY, date(2026, 1, 12));
        assert_eq!(days.kept, 1);
        assert_eq!((days.days[0].count, days.days[0].is_met), (4.0, true));
        assert_eq!((days.days[1].share, days.days[1].is_met), (0.5, false));
    }

    #[test]
    fn less_and_less_is_a_limit_that_goes_down_to_where_it_should_be() {
        let steps = Steps {
            to: 3.0,
            by: 1.0,
            every: 2,
        };
        let limit = aim_from(1, 5.0, true, Some(steps));
        let on = |day| amount_on(&limit, date(2026, 1, day));
        assert_eq!(
            [on(1), on(2), on(3), on(5), on(20)],
            [5.0, 5.0, 4.0, 3.0, 3.0]
        );
        let all = [
            (date(2026, 1, 1), 5.0),
            (date(2026, 1, 3), 5.0),
            (date(2026, 1, 4), 0.0),
        ];
        let days = days(habit(), aims(vec![limit]), &all, &JANUARY, date(2026, 1, 4));
        let met: Vec<bool> = days.days.iter().map(|day| day.is_met).collect();
        assert_eq!(met, [true, false, true]);
    }

    #[test]
    fn what_is_in_its_section_is_read_as_what_it_is() {
        let day = date(2026, 1, 1);
        let read = |set: &Set| read(set, day, "run");
        assert!(matches!(read(&Set::text("done")), Some(Is::Tick(1.0))));
        assert!(matches!(read(&Set::text("2,5")), Some(Is::Tick(2.5))));
        assert!(read(&Set::text("in the rain")).is_none());
        let limit = aim_from(1, 5.0, true, None);
        assert!(matches!(read(&aim(&limit)), Some(Is::Aim(aim)) if aim == limit));
        let mut look_of = habit().is;
        assert!(look(&look_of).is_none());
        look_of.unit = Some("km".into());
        assert!(matches!(
            read(&look(&look_of).unwrap()),
            Some(Is::Look { unit: Some(_), .. })
        ));
    }

    #[test]
    fn together_a_habit_counts_from_when_it_began() {
        let of = |days: &[i8]| {
            let all: Vec<_> = days.iter().map(|day| (date(2026, 1, *day), 1.0)).collect();
            super::days(habit(), Vec::new(), &all, &JANUARY, date(2026, 1, 9))
        };
        let total = total(&[of(&[1, 5]), of(&[5]), of(&[6])]);
        let read: Vec<_> = total
            .iter()
            .map(|day| (day.day.day(), day.is_met))
            .collect();
        assert_eq!(read, [(1, true), (5, true), (6, false)]);
    }
}
