//! What a line could be that somebody typed: `dentist friday 14:30`, `coffee 3.50`, `bench 3x12
//! 60kg` or only `calm`.

use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::{Span, ToSpan};
use shared::parts::{
    CALENDAR, CLOCK, Eaten, Event, Every, FITNESS, Felt, FoodKind, HABITS, Heavy, Kept, Lifted,
    MONEY, MOODS, Meal, Meant, Mood, NOTEBOOK, Note, Order, Paid, Piece, Reminder, Spot, Todo,
    Unit, Weight, Write,
};
use termina_core::{Is, handle};

use super::book::{Book, Trouble};
use super::set::{clock, is_same, number};
use super::{habits, money, moods};

/// Where a line goes that is nothing else.
const QUICK: &str = "Quick notes";
/// For a reminder that has a day and no time.
const MORNING: Time = jiff::civil::time(9, 0, 0, 0);

/// What the parts have in them, but for what is locked.
pub struct Known {
    habits: Vec<(String, String)>,
    moods: Vec<Kept<Mood>>,
    foods: Vec<Kept<FoodKind>>,
    accounts: Vec<String>,
    budgets: Vec<String>,
    digits: u8,
    /// Of a weight that is only a number.
    unit: Unit,
    quick: Option<String>,
    shows: Vec<&'static str>,
}

impl Known {
    pub fn of(book: &Book) -> Result<Self, Trouble> {
        let all = [CALENDAR, CLOCK, FITNESS, HABITS, MONEY, MOODS, NOTEBOOK];
        let shows = all.into_iter().filter(|part| book.lock.shows(part));
        let mut known = Self {
            shows: shows.collect(),
            digits: book.digits()?,
            unit: book.units.now(),
            habits: Vec::new(),
            moods: Vec::new(),
            foods: Vec::new(),
            accounts: Vec::new(),
            budgets: Vec::new(),
            quick: None,
        };
        if known.has(HABITS)
            && let Some(section) = book.things.section_id(&[habits::PATH])?
        {
            for one in book.things.under(Some(section), false)? {
                if let Is::Section(name) = one.is {
                    known.habits.push((one.id.to_string(), name));
                }
            }
        }
        if known.has(MOODS) {
            known.moods = book.all()?;
            if known.moods.is_empty() {
                known.moods = moods::first();
            }
        }
        if known.has(FITNESS) {
            known.foods = book.all()?;
        }
        if known.has(MONEY) {
            let accounts = book.all_with::<shared::parts::Account>(known.digits)?.0;
            known.accounts = accounts.into_iter().map(|one| one.is.name).collect();
            let budgets = book.all_with::<shared::parts::Budget>(known.digits)?.0;
            known.budgets = budgets.into_iter().map(|one| one.is.what_for).collect();
        }
        if known.has(NOTEBOOK) {
            let quick = book.things.section_id(&[QUICK])?;
            known.quick = quick.map(|id| id.to_string());
        }
        Ok(known)
    }

    fn has(&self, part: &str) -> bool {
        self.shows.contains(&part)
    }
}

/// The words of a line, with those taken out that say when.
#[derive(Default)]
struct When {
    rest: Vec<String>,
    day: Option<Date>,
    time: Option<Time>,
    until: Option<Time>,
    every: Option<Every>,
}

fn weekday(word: &str) -> Option<Weekday> {
    const DAYS: [(&str, Weekday); 7] = [
        ("monday", Weekday::Monday),
        ("tuesday", Weekday::Tuesday),
        ("wednesday", Weekday::Wednesday),
        ("thursday", Weekday::Thursday),
        ("friday", Weekday::Friday),
        ("saturday", Weekday::Saturday),
        ("sunday", Weekday::Sunday),
    ];
    // `mon` and `thurs` too. `sun`, `sat` and `wed` are words of their own.
    let is_short = |day: &str| {
        word.len() >= 3 && day.starts_with(word) && !["sun", "sat", "wed"].contains(&word)
    };
    let found = DAYS
        .into_iter()
        .find(|(day, _)| *day == word || is_short(day));
    found.map(|(_, day)| day)
}

fn month(word: &str) -> Option<i8> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let is = |month: &&str| word.len() >= 3 && month.starts_with(word);
    let at = MONTHS.iter().position(is)?;
    i8::try_from(at + 1).ok()
}

/// `14:30`, `2:30pm` or `3pm`. A point would be an amount of money.
fn time_in(word: &str) -> Option<Time> {
    let (digits, adds) = match (word.strip_suffix("pm"), word.strip_suffix("am")) {
        (Some(digits), _) => (digits, Some(12)),
        (_, Some(digits)) => (digits, Some(0)),
        _ => (word, None),
    };
    if !digits.contains(':') && adds.is_none() || digits.contains('.') {
        return None;
    }
    let time = super::set::time(digits)?;
    match adds {
        None => Some(time),
        Some(adds) if (1..=12).contains(&time.hour()) => {
            Time::new(time.hour() % 12 + adds, time.minute(), 0, 0).ok()
        }
        Some(_) => None,
    }
}

fn times_in(word: &str) -> Option<(Time, Option<Time>)> {
    if let Some((from, until)) = word.split_once(['-', '–']) {
        return Some((time_in(from)?, Some(time_in(until)?)));
    }
    Some((time_in(word)?, None))
}

fn next(day: Weekday, today: Date) -> Option<Date> {
    today.nth_weekday(1, day).ok()
}

/// The one that comes, this year or the next.
fn day_of(month: i8, day: i8, today: Date) -> Option<Date> {
    let this = Date::new(today.year(), month, day)
        .ok()
        .filter(|day| *day >= today);
    this.or_else(|| Date::new(today.year() + 1, month, day).ok())
}

impl When {
    fn read(line: &str, now: DateTime) -> Self {
        let words: Vec<&str> = line.split_whitespace().collect();
        let (mut when, mut at, today) = (Self::default(), 0, now.date());
        while at < words.len() {
            let taken = when.take(&words[at..], today);
            if taken == 0 {
                when.rest.push(words[at].into());
            }
            at += taken.max(1);
        }
        when
    }

    /// How many words said when.
    fn take(&mut self, words: &[&str], today: Date) -> usize {
        let word = |n: usize| {
            let word = words.get(n).map(|word| word.to_lowercase());
            word.map(|word| word.trim_end_matches(',').to_owned())
        };
        let first = word(0).unwrap_or_default();
        let second = word(1);
        let after = |n: i64| today.checked_add(Span::new().days(n)).ok();
        // `on friday` and `at 14:30`, and the word itself stays when nothing comes after it.
        if ["on", "at", "from", "by"].contains(&first.as_str()) && words.len() > 1 {
            if first == "at" && self.time.is_none() {
                let hour = second.as_deref().and_then(super::set::time);
                if let Some(time) =
                    hour.filter(|_| second.as_deref().is_some_and(|w| !w.contains('.')))
                {
                    self.time = Some(time);
                    return 2;
                }
            }
            let taken = self.take(&words[1..], today);
            return if taken == 0 { 0 } else { taken + 1 };
        }
        if self.every.is_none() {
            let every = match (first.as_str(), second.as_deref()) {
                ("daily", _) => Some((Every::Day, 1)),
                ("weekly", _) => Some((Every::Week, 1)),
                ("monthly", _) => Some((Every::Month, 1)),
                ("yearly", _) => Some((Every::Year, 1)),
                ("every", Some("day")) => Some((Every::Day, 2)),
                ("every", Some("weekday")) => Some((Every::Weekday, 2)),
                ("every", Some("week")) => Some((Every::Week, 2)),
                ("every", Some("month")) => Some((Every::Month, 2)),
                ("every", Some("year")) => Some((Every::Year, 2)),
                _ => None,
            };
            if let Some((every, taken)) = every {
                self.every = Some(every);
                return taken;
            }
            let named = second
                .as_deref()
                .and_then(weekday)
                .filter(|_| first == "every");
            if let Some(day) = named {
                self.every = Some(Every::Week);
                self.day = if today.weekday() == day {
                    Some(today)
                } else {
                    next(day, today)
                };
                return 2;
            }
        }
        if self.day.is_none() {
            let is_next = first == "next";
            let named = if is_next {
                second.as_deref()
            } else {
                Some(first.as_str())
            };
            let day = match first.as_str() {
                "today" | "tonight" => Some((today, 1)),
                "tomorrow" => after(1).map(|day| (day, 1)),
                "yesterday" => after(-1).map(|day| (day, 1)),
                _ => named
                    .and_then(weekday)
                    .and_then(|day| next(day, today))
                    .map(|day| (day, 1 + usize::from(is_next))),
            };
            let day = day.or_else(|| Some((first.parse::<Date>().ok()?, 1)));
            let day = day.or_else(|| {
                let digits = |word: &str| -> Option<i8> {
                    let ends = ["st", "nd", "rd", "th", "."];
                    let digits = ends.iter().find_map(|end| word.strip_suffix(end));
                    digits.unwrap_or(word).parse().ok()
                };
                let second = second.as_deref()?;
                let found = match (digits(&first), month(second)) {
                    (Some(day), Some(month)) => day_of(month, day, today),
                    _ => day_of(month(&first)?, digits(second)?, today),
                };
                Some((found?, 2))
            });
            if let Some((day, taken)) = day {
                self.day = Some(day);
                return taken;
            }
        }
        if self.time.is_none()
            && let Some((time, until)) = times_in(&first)
        {
            (self.time, self.until) = (Some(time), until);
            return 1;
        }
        0
    }

    fn name(&self) -> String {
        self.rest.join(" ")
    }

    fn says(&self, day: Date) -> String {
        let mut says = day.strftime("%A %-d %B").to_string();
        if let Some(time) = self.time {
            says += &format!(" at {}", clock(time));
        }
        let every = self.every.map(|every| match every {
            Every::Day => "every day",
            Every::Weekday => "Monday to Friday",
            Every::Week => "every week",
            Every::TwoWeeks => "every two weeks",
            Every::Month => "every month",
            Every::Year => "every year",
        });
        every.map_or(says.clone(), |every| format!("{says}, {every}"))
    }
}

fn one(says: impl Into<String>, piece: Piece) -> Meant {
    Meant {
        says: says.into(),
        writes: vec![Write::New(piece)],
    }
}

/// What a line could be, if it is one of these.
type Tries = fn(&str, &When, &Known, DateTime) -> Option<Meant>;

/// The number at the end, and what is before it.
fn number_last(words: &[String]) -> Option<(f64, &[String])> {
    let (last, before) = words.split_last()?;
    Some((number(last)?, before))
}

pub fn meant(line: &str, known: &Known, now: DateTime) -> Vec<Meant> {
    let line = line.trim();
    if line.is_empty() {
        return Vec::new();
    }
    let when = When::read(line, now);
    let mut all = Vec::new();
    // Only those that fit are tried, and the surest comes first.
    let tries: [Tries; 8] = [reminder, todo, habit, mood, weight, lifted, eaten, paid];
    all.extend(
        tries
            .iter()
            .filter_map(|this| this(line, &when, known, now)),
    );
    let has_when = when.day.is_some() || when.time.is_some() || when.every.is_some();
    if known.has(CALENDAR) {
        let event = event(&when, now).filter(|_| has_when);
        all.extend(event);
        if !all
            .iter()
            .any(|one| matches!(one.writes[..], [Write::New(Piece::Todo(_))]))
        {
            all.extend(to_do(&when, line));
        }
    }
    all.extend(note(line, known));
    all
}

fn starts<'a>(line: &'a str, with: &[&str]) -> Option<&'a str> {
    with.iter().find_map(|start| {
        let head = line.get(..start.len())?;
        let rest = line.get(start.len()..)?;
        let is_whole = rest.starts_with([' ', ':']);
        let rest = rest.trim_start_matches([' ', ':']);
        (head.eq_ignore_ascii_case(start) && is_whole && !rest.is_empty()).then_some(rest)
    })
}

fn reminder(line: &str, _: &When, known: &Known, now: DateTime) -> Option<Meant> {
    const STARTS: &[&str] = &[
        "remind me to",
        "remind me of",
        "remind me",
        "reminder",
        "remind",
    ];
    let line = starts(line, STARTS).filter(|_| known.has(CLOCK))?;
    let mut when = When::read(line, now);
    let time = *when.time.get_or_insert(MORNING);
    // Today, unless that has been.
    let is_over = time <= now.time();
    let day = when.day.or_else(|| {
        if is_over {
            now.date().tomorrow().ok()
        } else {
            Some(now.date())
        }
    })?;
    let name = Some(when.name()).filter(|name| !name.is_empty())?;
    Some(one(
        format!("Reminder: {}", when.says(day)),
        Piece::Reminder(Reminder {
            name,
            day,
            time,
            every: when.every,
        }),
    ))
}

fn to_do(when: &When, line: &str) -> Option<Meant> {
    let name = when.name();
    let name = if name.is_empty() { line.into() } else { name };
    let by = when.day.map(|day| day.strftime("%A %-d %B").to_string());
    Some(one(
        by.map_or("To-do".into(), |by| format!("To-do by {by}")),
        Piece::Todo(Todo {
            name,
            list: None,
            by: when.day,
            done: None,
        }),
    ))
}

fn todo(line: &str, _: &When, known: &Known, now: DateTime) -> Option<Meant> {
    let line = starts(line, &["to-do", "todo", "task", "[]", "[ ]"])?;
    to_do(&When::read(line, now), line).filter(|_| known.has(CALENDAR))
}

fn habit(_: &str, when: &When, known: &Known, now: DateTime) -> Option<Meant> {
    let day = when.day.unwrap_or(now.date());
    if when.time.is_some() || day > now.date() {
        return None;
    }
    let is = |words: &[String]| {
        let name = words.join(" ");
        known.habits.iter().find(|(_, habit)| is_same(habit, &name))
    };
    let (count, (id, name)) = match is(&when.rest) {
        Some(habit) => (1.0, habit),
        None => {
            let (count, before) = number_last(&when.rest)?;
            (count, is(before)?)
        }
    };
    let says = if count == 1.0 {
        format!("{name}: done")
    } else {
        format!("{name}: {count}")
    };
    Some(Meant {
        says,
        writes: vec![Write::Tick {
            habit: id.clone(),
            day,
            count: Some(count),
        }],
    })
}

fn mood(_: &str, when: &When, known: &Known, now: DateTime) -> Option<Meant> {
    let day = when.day.unwrap_or(now.date());
    let skipped = ["felt", "feeling", "feel", "i", "and", "am", "a", "bit"];
    let words = when.rest.iter().map(|word| word.trim_end_matches(','));
    let words = words.filter(|word| !skipped.contains(&word.to_lowercase().as_str()));
    let mood = |word: &str| {
        let mut moods = known.moods.iter();
        moods
            .find(|mood| is_same(&mood.is.name, word))
            .map(|mood| mood.is.name.clone())
    };
    let moods: Vec<String> = words.map(mood).collect::<Option<_>>()?;
    if moods.is_empty() || day > now.date() {
        return None;
    }
    let time = when.time.or((day == now.date()).then(|| now.time()));
    Some(one(
        format!("Mood: {}", moods.join(", ")),
        Piece::Felt(Felt {
            day,
            time,
            moods,
            note: None,
        }),
    ))
}

/// The weight at the end, as `60kg`, `60 kg`, `@60` or `60`, with what is before it.
fn heavy_last(words: &[String], unit: Unit) -> Option<(Heavy, &[String])> {
    let (last, before) = words.split_last()?;
    let read = |word: &str, unit| Heavy::read(word.trim_start_matches('@'), unit);
    if let Some(said) = Unit::read(last) {
        let (much, before) = before.split_last()?;
        // `60 kg kg` is nothing.
        number(much.trim_start_matches('@'))?;
        return Some((read(much, said)?, before));
    }
    Some((read(last, unit)?, before))
}

fn weight(_: &str, when: &When, known: &Known, now: DateTime) -> Option<Meant> {
    let (weight, before) = heavy_last(&when.rest, known.unit)?;
    let name = before.join(" ").to_lowercase();
    let is_it = ["weight", "i weigh", "my weight"].contains(&name.as_str());
    let day = when.day.unwrap_or(now.date());
    (is_it && known.has(FITNESS) && weight.much > 0.0 && day <= now.date()).then(|| {
        one(
            format!("Weight: {weight}"),
            Piece::Weight(Weight { day, weight }),
        )
    })
}

/// `bench 3x12 60kg`, `pull-ups 3x8`, or one set, as `squat 5 135lb`.
fn lifted(_: &str, when: &When, known: &Known, now: DateTime) -> Option<Meant> {
    let words = &when.rest;
    let sets = |word: &String| {
        let (sets, reps) = word.split_once(['x', 'X', '×'])?;
        let (sets, reps): (u32, u32) = (sets.parse().ok()?, reps.parse().ok()?);
        ((1..=20).contains(&sets) && (1..=1000).contains(&reps)).then_some((sets, reps))
    };
    let (name, sets, reps, weight) = match words.iter().position(|word| sets(word).is_some()) {
        Some(at) => {
            let (sets, reps) = sets(&words[at])?;
            let weight = match &words[at + 1..] {
                [] => None,
                after => {
                    let (weight, before) = heavy_last(after, known.unit)?;
                    Some(weight).filter(|_| before.is_empty())
                }
            };
            // Something else comes after it.
            if weight.is_none() && at + 1 < words.len() {
                return None;
            }
            (words[..at].join(" "), sets, reps, weight)
        }
        None => {
            // Only with its unit, or `room 5 135` would be one.
            let is_said = words.last()?.ends_with(char::is_alphabetic);
            let (weight, before) = heavy_last(words, known.unit).filter(|_| is_said)?;
            let (reps, name) = before.split_last()?;
            let reps = reps.parse().ok().filter(|reps| (1..=1000).contains(reps))?;
            (name.join(" "), 1, reps, Some(weight))
        }
    };
    let day = when.day.unwrap_or(now.date());
    if name.is_empty() || !known.has(FITNESS) || day > now.date() {
        return None;
    }
    let with = weight.map_or(String::new(), |weight| format!(" with {weight}"));
    let times = if sets == 1 {
        "1 set"
    } else {
        &format!("{sets} sets")
    };
    let says = format!("{name}: {times} of {reps}{with}");
    let set = Write::New(Piece::Lifted(Lifted {
        day,
        name,
        reps,
        weight,
    }));
    Some(Meant {
        says,
        writes: vec![set; sets as usize],
    })
}

fn meal(now: Time) -> Meal {
    match (now.hour(), now.minute()) {
        (0..=9, _) | (10, 0..=29) => Meal::Breakfast,
        (10..=13, _) | (14, 0..=29) => Meal::Lunch,
        (17..=20, _) => Meal::Dinner,
        _ => Meal::Snack,
    }
}

fn eaten(_: &str, when: &When, known: &Known, now: DateTime) -> Option<Meant> {
    let find = |words: &[String]| {
        let name = words.join(" ");
        known
            .foods
            .iter()
            .find(|food| is_same(&food.is.name, &name))
    };
    let (servings, food) = match find(&when.rest) {
        Some(food) => (1.0, food),
        None => {
            let last = number_last(&when.rest).and_then(|(much, name)| Some((much, find(name)?)));
            let first = || {
                let (first, name) = when.rest.split_first()?;
                Some((number(first)?, find(name)?))
            };
            last.or_else(first)?
        }
    };
    let day = when.day.unwrap_or(now.date());
    if servings <= 0.0 || day > now.date() {
        return None;
    }
    let mut amounts = food.is.amounts;
    for much in [
        &mut amounts.calories,
        &mut amounts.protein,
        &mut amounts.carbs,
        &mut amounts.fat,
    ] {
        *much *= servings;
    }
    Some(one(
        format!("Eaten: {} × {servings}", food.is.name),
        Piece::Eaten(Eaten {
            day,
            meal: meal(when.time.unwrap_or(now.time())),
            food: food.is.name.clone(),
            servings,
            amounts,
        }),
    ))
}

/// `coffee 3.50` was spent, and `+1200 salary` was earned.
fn paid(_: &str, when: &When, known: &Known, now: DateTime) -> Option<Meant> {
    let account = known.accounts.first()?;
    let signs = ['$', '€', '£', '¥'];
    let much = |word: &str| {
        let is_marked = word.contains(signs) || word.starts_with('+') || word.contains(['.', ',']);
        let bare = word.replace(signs, "");
        money::amount(&bare, known.digits).filter(|_| is_marked)
    };
    let mut marked = when.rest.iter().enumerate();
    let (at, amount) = marked.find_map(|(at, word)| Some((at, much(word)?)))?;
    let is_earned = when.rest[at].starts_with('+');
    let mut words = when.rest.clone();
    words.remove(at);
    let is_in = |name: &String, words: &[String]| {
        words.iter().any(|word| is_same(word, name)) && !handle(name).is_empty()
    };
    let named = known.accounts.iter().find(|name| is_in(name, &words));
    let what_for = known.budgets.iter().find(|name| is_in(name, &words));
    let day = when.day.unwrap_or(now.date());
    if amount == 0 || day > now.date() {
        return None;
    }
    let amount = if is_earned { amount } else { -amount.abs() };
    let shown = money::shown(amount.abs(), known.digits);
    let account = named.unwrap_or(account);
    let what = if is_earned { "Earned" } else { "Spent" };
    Some(one(
        format!("{what}: {shown}, {account}"),
        Piece::Paid(Paid {
            day,
            account: account.clone(),
            amount,
            what_for: what_for.cloned(),
            note: Some(words.join(" ")).filter(|words| !words.is_empty()),
            to: None,
        }),
    ))
}

fn event(when: &When, now: DateTime) -> Option<Meant> {
    let name = Some(when.name()).filter(|name| !name.is_empty())?;
    let is_over = when.time.is_some_and(|time| time <= now.time());
    let day = when
        .day
        .or_else(|| now.date().checked_add(i64::from(is_over).days()).ok())?;
    Some(one(
        when.says(day),
        Piece::Event(Event {
            name,
            day,
            time: when.time,
            until: when.until,
            last_day: None,
            place: None,
            colour: None,
            every: when.every,
            ends: None,
            skips: Vec::new(),
        }),
    ))
}

fn note(line: &str, known: &Known) -> Option<Meant> {
    let at = |page: Option<String>| Spot {
        page,
        order: Order::Last,
    };
    let text = line.to_owned();
    let writes = match &known.quick {
        Some(quick) => vec![Note::Block {
            at: at(Some(quick.clone())),
            text,
        }],
        None => vec![
            Note::NewPage {
                at: at(None),
                name: QUICK.into(),
            },
            Note::Block {
                at: at(Some("#0".into())),
                text,
            },
        ],
    };
    known.has(NOTEBOOK).then(|| Meant {
        says: format!("A note, on {QUICK}"),
        writes: writes.into_iter().map(Write::Note).collect(),
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};
    use shared::parts::Amounts;

    use super::*;

    // A Tuesday.
    const NOW: DateTime = date(2026, 1, 6).at(12, 0, 0, 0);

    fn known() -> Known {
        Known {
            habits: vec![
                ("h1".into(), "Water".into()),
                ("h2".into(), "Read a book".into()),
            ],
            moods: moods::first(),
            foods: vec![Kept {
                id: "f".into(),
                is: FoodKind {
                    name: "Oats".into(),
                    serving: "50 g".into(),
                    amounts: Amounts {
                        calories: 190.0,
                        ..Amounts::default()
                    },
                },
            }],
            accounts: vec!["Bank".into(), "Cash".into()],
            budgets: vec!["Food".into()],
            digits: 2,
            unit: Unit::Lb,
            quick: Some("q".into()),
            shows: vec![CALENDAR, CLOCK, FITNESS, HABITS, MONEY, MOODS, NOTEBOOK],
        }
    }

    fn first(line: &str) -> Vec<Write> {
        meant(line, &known(), NOW).remove(0).writes
    }

    #[test]
    fn a_day_and_a_time_make_it_an_event() {
        for (line, name, day, at, every) in [
            (
                "dentist friday 14:30",
                "dentist",
                date(2026, 1, 9),
                Some(time(14, 30, 0, 0)),
                None,
            ),
            (
                "Lunch with Anna tomorrow at 1pm",
                "Lunch with Anna",
                date(2026, 1, 7),
                Some(time(13, 0, 0, 0)),
                None,
            ),
            ("party 5 jan", "party", date(2027, 1, 5), None, None),
            ("trip on March 3rd", "trip", date(2026, 3, 3), None, None),
            (
                "gym every monday 18:00",
                "gym",
                date(2026, 1, 12),
                Some(time(18, 0, 0, 0)),
                Some(Every::Week),
            ),
            (
                "standup 9:00",
                "standup",
                date(2026, 1, 7),
                Some(time(9, 0, 0, 0)),
                None,
            ),
            (
                "call at 15",
                "call",
                date(2026, 1, 6),
                Some(time(15, 0, 0, 0)),
                None,
            ),
            ("exam 2026-02-01", "exam", date(2026, 2, 1), None, None),
        ] {
            let all = first(line);
            let [Write::New(Piece::Event(event))] = &all[..] else {
                panic!("{line}: {all:?}");
            };
            let read = (event.name.as_str(), event.day, event.time, event.every);
            assert_eq!(read, (name, day, at, every), "{line}");
        }
    }

    #[test]
    fn each_part_knows_its_own() {
        assert!(
            matches!(&first("water 3")[..], [Write::Tick { habit, count: Some(3.0), .. }] if habit == "h1")
        );
        assert!(matches!(&first("read a book")[..], [Write::Tick { habit, .. }] if habit == "h2"));
        assert!(matches!(&first("feeling calm and tired")[..],
            [Write::New(Piece::Felt(felt))] if felt.moods == ["Calm", "Tired"]));
        assert!(matches!(&first("weight 72.5 kg")[..],
            [Write::New(Piece::Weight(weight))] if weight.weight.to_string() == "72.5 kg"));
        assert!(matches!(&first("bench 3x12 60kg")[..],
            [Write::New(Piece::Lifted(set)), _, _] if set.reps == 12));
        assert!(matches!(&first("2 oats")[..],
            [Write::New(Piece::Eaten(eaten))] if eaten.amounts.calories == 380.0));
        assert!(matches!(&first("coffee 3.50 cash")[..],
            [Write::New(Piece::Paid(paid))] if paid.amount == -350 && paid.account == "Cash"));
        assert!(matches!(&first("+1200 salary")[..],
            [Write::New(Piece::Paid(paid))] if paid.amount == 120_000));
        assert!(matches!(&first("remind me to call mum at 18:00")[..],
            [Write::New(Piece::Reminder(one))] if one.name == "call mum" && one.day == NOW.date()));
        assert!(matches!(&first("todo taxes by friday")[..],
            [Write::New(Piece::Todo(todo))] if todo.name == "taxes" && todo.by.is_some()));
    }

    #[test]
    fn a_weight_keeps_the_unit_it_was_typed_with() {
        for (line, sets, reps, weight) in [
            ("squat 5 135lb", 1, 5, Some("135 lb")),
            ("squat 5 135 kg", 1, 5, Some("135 kg")),
            ("bench 3x12 60kg", 3, 12, Some("60 kg")),
            ("bench 3x12 @60 KG", 3, 12, Some("60 kg")),
            ("bench 3x12 135", 3, 12, Some("135 lb")),
            ("pull-ups 3x8", 3, 8, None),
        ] {
            let all = first(line);
            let [Write::New(Piece::Lifted(set)), ..] = &all[..] else {
                panic!("{line}: {all:?}");
            };
            let is = set.weight.map(|weight| weight.to_string());
            let read = (all.len(), set.reps, is.as_deref());
            assert_eq!(read, (sets, reps, weight), "{line}");
        }
        for line in [
            "room 5 135",
            "bench 3x12 60 cm",
            "bench 3x12 60 kg today or so",
        ] {
            let is_one = |one: &Write| matches!(one, Write::New(Piece::Lifted(_)));
            assert!(!first(line).iter().any(is_one), "{line}");
        }
        let says = |line: &str| meant(line, &known(), NOW).remove(0).says;
        assert_eq!(says("squat 5 135lb"), "squat: 1 set of 5 with 135 lb");
        assert_eq!(says("weight 160"), "Weight: 160 lb");
    }

    #[test]
    fn anything_else_is_a_to_do_or_a_note_and_locked_parts_say_nothing() {
        let all = meant("buy milk and eggs", &known(), NOW);
        assert_eq!(all.len(), 2);
        assert!(matches!(&all[0].writes[..], [Write::New(Piece::Todo(_))]));
        assert!(matches!(
            &all[1].writes[..],
            [Write::Note(Note::Block { .. })]
        ));
        assert!(meant("  ", &known(), NOW).is_empty());
        let locked = Known {
            shows: vec![NOTEBOOK],
            quick: None,
            ..known()
        };
        let all = meant("calm friday 14:30", &locked, NOW);
        assert_eq!(all.len(), 1);
        assert!(matches!(
            &all[0].writes[..],
            [Write::Note(Note::NewPage { .. }), _]
        ));
    }
}
