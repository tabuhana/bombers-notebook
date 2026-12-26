//! What the apps of the old Bombers kept, as the parts keep it. What a part has no place for goes
//! along under a name of its own, and what can't go along is counted with the reason.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::{Date, DateTime, Time};
use jiff::{Span, ToSpan};
use serde_json::Value;
use shared::parts::{
    Account, Aim, Amounts, Bill, Budget, Currency, Eaten, Event, Every, Exercise, Feel, Felt,
    FoodGoal, FoodKind, Goal, Habit, Heavy, Lifted, Meal, Mood, Paid, Piece, Reminder, Steps, Todo,
    Unit, Weekday,
};
use termina_core::handle;

use super::drawings;
use super::files::{self, INVITE};
use super::kept::{App, ITSELF, Old, Row};
use crate::notes::set::{Set, clock};
use crate::notes::{money, moods};

const UNREADABLE: &str = "it isn't whole in there";
const NOTHING_IN_IT: &str = "there is nothing in it";

/// Something that comes over whole or not at all.
pub struct Item {
    /// What it goes by in the old Bombers. The first one is what others here know it by.
    pub keys: Vec<String>,
    /// How the user calls it, and how many that is.
    pub counts: Vec<(&'static str, u32)>,
    pub is: Is,
}

pub enum Is {
    /// Each with the names that have no place in the part.
    Pieces(Vec<(Piece, Set)>),
    Habit {
        habit: Habit,
        aims: Vec<Aim>,
        more: Set,
    },
    /// The habit goes by the key it has here.
    Tick {
        habit: String,
        day: Date,
        count: f64,
        is_counted: bool,
    },
    Page(super::pages::Page),
    Person(super::people::Person),
    /// Two people, by their keys.
    Tie([String; 2]),
    /// What the two are to each other.
    TieName([String; 2], String),
    /// It isn't in the notes, and is only counted with them.
    Elsewhere,
}

#[derive(Default)]
pub struct Over {
    /// In the order they have to be written.
    pub items: Vec<Item>,
    pub nots: Vec<(&'static str, &'static str, u32)>,
    /// What a later Bombers may have a place for, by what each goes by.
    pub waits: BTreeSet<String>,
    pub currency: Option<String>,
}

impl Over {
    pub fn puts(&mut self, keys: Vec<String>, what: &'static str, is: Is) {
        let counts = vec![(what, 1)];
        self.items.push(Item { keys, counts, is });
    }

    fn piece(&mut self, keys: Vec<String>, what: &'static str, piece: Piece, more: Set) {
        self.puts(keys, what, Is::Pieces(vec![(piece, more)]));
    }

    pub fn not(&mut self, what: &'static str, why: &'static str) {
        self.nots.push((what, why, 1));
    }

    pub fn waits(&mut self, keys: Vec<String>, what: &'static str, why: &'static str) {
        self.not(what, why);
        self.waits.extend(keys);
    }

    fn left(&mut self, app: &App) {
        let why = "it is only in the older file, so it was thrown away there or never moved on";
        let left = app.left.iter().map(|(what, many)| (*what, why, *many));
        self.nots.extend(left);
    }
}

/// Here a name is all there is, so no two may have the same one.
#[derive(Default)]
pub struct Called {
    by_id: BTreeMap<String, String>,
    taken: BTreeSet<String>,
}

impl Called {
    /// Of all that are there, and then of what is gone, which can still be spoken of.
    pub fn of(app: &App, kind: &str) -> Self {
        let mut called = Self::default();
        for row in app.there(kind) {
            if let Some(name) = row.text("name").or_else(|| row.text("emoji")) {
                called.take(&row.id, name);
            }
        }
        for row in app.all(kind).filter(|row| row.is_gone) {
            if let Some(name) = row.text("name") {
                called.by_id.insert(row.id.clone(), name.into());
            }
        }
        called
    }

    fn take(&mut self, id: &str, name: &str) {
        let mut mine = name.to_owned();
        let mut n = 2;
        while !self.taken.insert(handle(&mine)) {
            mine = format!("{name} {n}");
            n += 1;
        }
        self.by_id.insert(id.into(), mine);
    }

    pub fn get(&self, id: Option<&str>) -> Option<String> {
        self.by_id.get(id?).cloned()
    }
}

pub fn all(old: &Old, today: Date) -> Over {
    let mut over = Over::default();
    of_moods(old.app("moods"), &mut over);
    of_calendar(old, today, &mut over);
    of_todos(old.app("todo"), &mut over);
    of_habits(old.app("habits"), &mut over);
    of_food(old.app("food"), &mut over);
    of_workouts(old.app("workout"), &mut over);
    of_money(old.app("money"), &mut over);
    over
}

/// Such as `mood 7` for one that was gone before anything was kept of it.
fn mood_of(id: &str) -> String {
    // The first ones have always had these numbers.
    let number = id.parse::<usize>().ok().and_then(|id| id.checked_sub(1));
    let first = number.and_then(|number| moods::first().into_iter().nth(number));
    first.map_or_else(|| format!("mood {id}"), |mood| mood.is.name)
}

fn feel_of(row: &Row) -> Feel {
    match row.text("feel") {
        Some("positive") => Feel::Good,
        Some("negative") => Feel::Bad,
        Some(_) => Feel::Neither,
        None => {
            let name = mood_of(&row.id);
            let first = moods::first().into_iter().find(|mood| mood.is.name == name);
            first.map_or(Feel::Neither, |mood| mood.is.feel)
        }
    }
}

fn of_moods(app: &App, over: &mut Over) {
    over.left(app);
    let names = Called::of(app, "mood");
    for row in app.there("mood") {
        let (Some(name), Some(colour)) = (names.get(Some(&row.id)), row.colour("colour")) else {
            over.not(files::MOODS, UNREADABLE);
            continue;
        };
        let mood = Mood {
            name,
            colour,
            face: row.own("emoji").unwrap_or_default(),
            feel: feel_of(row),
        };
        let keys = row.keys("moods/mood");
        over.piece(keys, files::MOODS, Piece::Mood(mood), Set::default());
    }
    let mut days: Vec<&Row> = app.there("log").collect();
    days.sort_by_key(|row| row.day("day"));
    for row in days {
        let Some(day) = row.day("day") else {
            over.not(files::ENTRIES, UNREADABLE);
            continue;
        };
        if row.text("time").is_some() && row.time("time").is_none() {
            over.not(files::ENTRIES, UNREADABLE);
            continue;
        }
        let known = row.texts("moods");
        let known = known.map(|id| names.get(Some(id)).unwrap_or_else(|| mood_of(id)));
        let gone = row.texts("gone_moods").map(mood_of);
        let felt = Felt {
            day,
            time: row.time("time"),
            moods: known.chain(gone).collect(),
            note: row.own("note"),
        };
        if felt.moods.is_empty() && felt.note.is_none() {
            over.not(files::ENTRIES, NOTHING_IN_IT);
            continue;
        }
        let keys = row.keys("moods/log");
        over.piece(keys, files::ENTRIES, Piece::Felt(felt), Set::default());
    }
}

/// One it doesn't know is only once, as in the old Bombers.
fn every(said: Option<&str>) -> Option<Every> {
    Some(match said? {
        "daily" => Every::Day,
        "weekly" => Every::Week,
        "monthly" => Every::Month,
        "yearly" => Every::Year,
        _ => return None,
    })
}

/// When it reminds. Without a time, the day is reminded of from nine in the morning.
fn reminds(said: Option<&str>, day: Date, time: Option<Time>) -> Option<DateTime> {
    let before: Span = match said? {
        "at" => 0.minutes(),
        "10m" => 10.minutes(),
        "30m" => 30.minutes(),
        "1h" => 60.minutes(),
        "1d" => 1.day(),
        _ => return None,
    };
    let begins = day.to_datetime(time.unwrap_or(Time::constant(9, 0, 0, 0)));
    begins.checked_sub(before).ok()
}

fn of_calendar(old: &Old, today: Date, over: &mut Over) {
    let app = old.app("calendar");
    over.left(app);
    let guests: Vec<&Row> = app.there("guest").collect();
    for row in app.there("event") {
        let (Some(name), Some(day)) = (row.own("title"), row.day("date")) else {
            over.not(files::EVENTS, UNREADABLE);
            continue;
        };
        let kind = row.text("type").and_then(|id| app.one("type", id));
        let with = guests
            .iter()
            .filter(|guest| guest.text("event") == Some(&row.id));
        let with = with.map(|guest| {
            let name = guest
                .own("name")
                .or_else(|| person(old, guest.text("person")?));
            let name = name.unwrap_or_else(|| "someone".into());
            match guest.text("reply") {
                Some("going") => format!("{name} (going)"),
                Some("no") => format!("{name} (not going)"),
                _ => name,
            }
        });
        let more = Set::default()
            .maybe("type", kind.and_then(|kind| kind.text("name")))
            .put_all("with", with);
        let (time, every) = (row.time("time"), every(row.text("repeat")));
        let event = Event {
            name: name.clone(),
            day,
            time,
            until: None,
            last_day: None,
            place: None,
            colour: kind.and_then(|kind| kind.colour("colour")),
            every,
            ends: None,
            skips: Vec::new(),
        };
        let mut pieces = vec![(Piece::Event(event), more)];
        let at = reminds(row.text("remind"), day, time);
        // One that has rung wouldn't ring again.
        if let Some(at) = at.filter(|at| every.is_some() || at.date() >= today) {
            let reminder = Reminder {
                name,
                day: at.date(),
                time: at.time(),
                every,
            };
            pieces.push((Piece::Reminder(reminder), Set::default()));
        }
        let keys = row.keys("calendar/event");
        over.puts(keys, files::EVENTS, Is::Pieces(pieces));
    }
    const INVITES: &str = "invites";
    for row in app.there(INVITE) {
        let (Some(name), Some(day)) = (row.own("title"), row.day("date")) else {
            over.not(INVITES, UNREADABLE);
            continue;
        };
        if row.is("gone") {
            over.not(INVITES, "it was called off");
            continue;
        }
        if row.text("reply") == Some("no") {
            over.not(INVITES, "you said no");
            continue;
        }
        let event = Event {
            name,
            day,
            time: row.time("time"),
            until: None,
            last_day: None,
            place: None,
            colour: row.colour("colour"),
            every: every(row.text("repeat")),
            ends: None,
            skips: Vec::new(),
        };
        let more = Set::default()
            .maybe("type", row.text("type"))
            .maybe("from", row.text("host"))
            .maybe("reply", row.text("reply"));
        let keys = row.keys("calendar/invite");
        over.piece(keys, INVITES, Piece::Event(event), more);
    }
}

/// A guest is known by any of the ids a person had.
fn person(old: &Old, id: &str) -> Option<String> {
    let mut people = old.app(ITSELF).all("person");
    let person = people.find(|person| {
        person.id == id || person.text("old_id") == Some(id) || person.text("account") == Some(id)
    });
    person?.own("name")
}

fn of_todos(app: &App, over: &mut Over) {
    over.left(app);
    for row in app.there("to-do") {
        let Some(name) = row.own("title") else {
            over.not(files::TODOS, UNREADABLE);
            continue;
        };
        let done = row.moment("done_at").map(|at| at.date());
        if row.is("done") && done.is_none() {
            over.not(files::TODOS, "it is done, and nothing says on which day");
            continue;
        }
        let list = row.text("list").and_then(|id| app.one("list", id));
        let todo = Todo {
            name,
            list: list.and_then(|list| list.own("name")),
            by: row.day("due"),
            done: done.filter(|_| row.is("done")),
        };
        // 4 is none.
        let priority = row.count("priority").filter(|priority| *priority < 4);
        let more = Set::default().maybe("priority", priority);
        over.piece(
            row.keys("todo/to-do"),
            files::TODOS,
            Piece::Todo(todo),
            more,
        );
    }
}

/// Its names begin with `before`.
fn aim(row: &Row, before: &str, from: Date) -> Option<Aim> {
    let number = |name: &str| row.number(&format!("{before}{name}"));
    let whole = |name: &str| number(name).unwrap_or(1.0).max(1.0).floor();
    let amount = number("now")?;
    let to = number("goal").unwrap_or(0.0);
    let steps = Steps {
        to,
        by: whole("step"),
        every: whole("every") as u32,
    };
    Some(Aim {
        habit: String::new(),
        from,
        amount,
        is_most: true,
        steps: (to < amount).then_some(steps),
    })
}

fn of_habits(app: &App, over: &mut Over) {
    over.left(app);
    let names = Called::of(app, "habit");
    let mut known: BTreeMap<&str, (String, bool)> = BTreeMap::new();
    for row in app.there("habit") {
        let (Some(name), Some(start)) = (names.get(Some(&row.id)), row.day("start")) else {
            over.not(files::HABITS, UNREADABLE);
            continue;
        };
        let is_less = row.text("kind") == Some("cut");
        let mut aims = Vec::new();
        if is_less {
            for past in app.there("taper") {
                let is_its = past.text("habit") == Some(&row.id);
                let from = past.day("from").filter(|_| is_its);
                aims.extend(from.and_then(|from| aim(past, "", from)));
            }
            let since = row.day("taper_since").unwrap_or(start);
            aims.extend(aim(row, "taper_", since));
        }
        let unit = row.own("taper_unit").filter(|_| is_less);
        let habit = Habit {
            name,
            colour: row.colour("colour"),
            unit,
        };
        let more = Set::default()
            .put("began", start)
            .maybe("sign", row.text("icon"))
            .maybe("kept-by", row.text("bound_app"));
        let keys = row.keys("habits/habit");
        let is_counted = habit.unit.is_some() || !aims.is_empty();
        if let Some(key) = keys.first() {
            known.insert(&row.id, (key.clone(), is_counted));
        }
        over.puts(keys, files::HABITS, Is::Habit { habit, aims, more });
    }
    for row in app.there("day") {
        let count = row.number("count");
        let count = count.or_else(|| row.is("done").then_some(1.0));
        let habit = row.text("habit").and_then(|id| known.get(id));
        let (Some((habit, is_counted)), Some(day)) = (habit, row.day("day")) else {
            over.not(files::HABIT_DAYS, UNREADABLE);
            continue;
        };
        // It was ticked and then unticked.
        let Some(count) = count.filter(|count| *is_counted || *count > 0.0) else {
            continue;
        };
        let tick = Is::Tick {
            habit: habit.clone(),
            day,
            count,
            is_counted: *is_counted,
        };
        over.puts(row.keys("habits/day"), files::HABIT_DAYS, tick);
    }
}

fn amounts(row: &Row, many: f64) -> Amounts {
    let much = |name: &str| {
        let much = row.number(name).unwrap_or(0.0) * many;
        (much * 10.0).round() / 10.0
    };
    Amounts {
        calories: much("kcal"),
        protein: much("protein"),
        carbs: much("carbs"),
        fat: much("fat"),
    }
}

fn of_food(app: &App, over: &mut Over) {
    over.left(app);
    let names = Called::of(app, "food");
    for row in app.there("food") {
        let Some(name) = names.get(Some(&row.id)) else {
            over.not(files::FOODS, UNREADABLE);
            continue;
        };
        if row.is("gone") {
            over.not(files::FOODS, "you had taken it off the list");
            continue;
        }
        let size = row.number("size").filter(|size| *size > 0.0).unwrap_or(1.0);
        let unit = row.text("unit").unwrap_or_default();
        let kind = FoodKind {
            name,
            serving: format!("{size} {unit}").trim().into(),
            amounts: amounts(row, 1.0),
        };
        let more = Set::default().maybe("favourite", row.is("fav").then_some("yes"));
        let keys = row.keys("food/food");
        over.piece(keys, files::FOODS, Piece::FoodKind(kind), more);
    }
    let mut eaten: Vec<&Row> = app.there("log").collect();
    eaten.sort_by_key(|row| row.day("day"));
    for row in eaten {
        let food = row.text("food").and_then(|id| app.one("food", id));
        let name = names.get(row.text("food"));
        let (Some(food), Some(name)) = (food, name) else {
            over.not(files::MEALS, "nothing is left of what was eaten");
            continue;
        };
        let meal = match row.text("meal") {
            Some("breakfast") => Meal::Breakfast,
            Some("lunch") => Meal::Lunch,
            Some("dinner") => Meal::Dinner,
            _ => Meal::Snack,
        };
        let servings = row.number("qty").filter(|servings| *servings > 0.0);
        let (Some(day), Some(servings)) = (row.day("day"), servings) else {
            over.not(files::MEALS, UNREADABLE);
            continue;
        };
        let eaten = Eaten {
            day,
            meal,
            food: name,
            servings,
            amounts: amounts(food, servings),
        };
        let more = Set::default().maybe("time", row.time("at").map(clock));
        over.piece(
            row.keys("food/log"),
            files::MEALS,
            Piece::Eaten(eaten),
            more,
        );
    }
    let goal = app.settings.get("targets").and_then(Value::as_object);
    // Until then it was only what the old Bombers came with.
    let is_picked = |goal: &&super::kept::Names| goal.get("chosen") == Some(&Value::Bool(true));
    if let Some(goal) = goal.filter(is_picked).and_then(food_goal) {
        let keys = vec!["food/targets".into()];
        let goal = Piece::FoodGoal(FoodGoal { amounts: goal });
        over.piece(keys, "food goals", goal, Set::default());
    }
}

/// It is in grams, or in how much of the calories each is.
fn food_goal(goal: &super::kept::Names) -> Option<Amounts> {
    let calories = goal.get("kcal")?.as_f64()?;
    let is_grams = goal.get("mode").and_then(Value::as_str) == Some("grams");
    let of = goal.get(if is_grams { "grams" } else { "split" })?;
    let much = |name: &str, in_a_gram: f64| {
        let much = of.get(name)?.as_f64()?;
        let grams = calories * much / 100.0 / in_a_gram;
        Some(if is_grams { much } else { grams.round() })
    };
    Some(Amounts {
        calories,
        protein: much("protein", 4.0)?,
        carbs: much("carbs", 4.0)?,
        fat: much("fat", 9.0)?,
    })
}

fn weekday(number: u64) -> Option<Weekday> {
    const DAYS: [Weekday; 7] = [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ];
    DAYS.get(usize::try_from(number).ok()?).copied()
}

fn exercise(row: &Row, name: String, routine: Option<&str>, on: Option<Weekday>) -> (Piece, Set) {
    let reps = row.count("rep_min").unwrap_or(1).max(1);
    let exercise = Exercise {
        name,
        routine: routine.map(Into::into),
        on,
        sets: row.count("sets").unwrap_or(1).max(1),
        reps,
        reps_to: row.count("rep_max").filter(|most| *most > reps),
        weight: None,
    };
    let step = row.number("step").filter(|step| *step > 0.0);
    let unit = row.text("step_unit").unwrap_or("kg");
    let step = step.map(|step| format!("{step} {unit}").trim().to_owned());
    let rest = row.count("rest").filter(|rest| *rest > 0);
    let more = Set::default()
        .maybe("rest", rest.map(|rest| format!("{rest} s")))
        .maybe("step", step);
    (Piece::Exercise(exercise), more)
}

fn of_workouts(app: &App, over: &mut Over) {
    over.left(app);
    // The same one can be in there twice under one name, and is the same one here.
    let name_of = |id: Option<&str>| app.one("exercise", id?)?.own("name");
    let mut planned: BTreeSet<&str> = BTreeSet::new();
    for row in app.there("routine") {
        let on: Vec<Option<Weekday>> = row
            .all("days")
            .filter_map(Value::as_u64)
            .map(weekday)
            .collect();
        let on = if on.is_empty() { vec![None] } else { on };
        let its = |one: &&Row| one.text("routine") == Some(&row.id);
        let mut pieces = Vec::new();
        let mut is_whole = true;
        for on in on {
            for one in app.there("routine-exercise").filter(its) {
                planned.extend(one.text("exercise"));
                let name = name_of(one.text("exercise")).or_else(|| one.own("name"));
                match name {
                    Some(name) => pieces.push(exercise(one, name, row.text("name"), on)),
                    None => is_whole = false,
                }
            }
        }
        if !is_whole {
            over.not(files::ROUTINES, UNREADABLE);
        } else if pieces.is_empty() {
            over.not(files::ROUTINES, NOTHING_IN_IT);
        } else {
            over.puts(
                row.keys("workout/routine"),
                files::ROUTINES,
                Is::Pieces(pieces),
            );
        }
    }
    const EXERCISES: &str = "exercises in no routine";
    for row in app
        .there("exercise")
        .filter(|row| !planned.contains(row.id.as_str()))
    {
        let Some(name) = row.own("name") else {
            over.not(EXERCISES, UNREADABLE);
            continue;
        };
        let (piece, more) = exercise(row, name, None, None);
        over.piece(row.keys("workout/exercise"), EXERCISES, piece, more);
    }
    let mut workouts: Vec<&Row> = app.there("workout").collect();
    workouts.sort_by_key(|row| (row.day("date"), row.moment("ended")));
    for row in workouts {
        let its = app
            .there("set")
            .filter(|set| set.text("workout") == Some(&row.id));
        let mut sets: Vec<&Row> = its.collect();
        sets.sort_by_key(|set| (set.whole("block"), set.whole("order")));
        let Some(day) = row.day("date") else {
            over.not(files::WORKOUTS, UNREADABLE);
            continue;
        };
        // Without one it was in kilos there.
        let Some(unit) = Unit::read(row.text("unit").unwrap_or("kg")) else {
            over.not(files::WORKOUTS, UNREADABLE);
            continue;
        };
        let mut pieces = Vec::new();
        for set in sets {
            let name = set
                .own("exercise_name")
                .or_else(|| name_of(set.text("exercise")));
            let Some(reps) = set.count("reps").filter(|reps| *reps > 0) else {
                continue;
            };
            let much = set.number("weight").filter(|much| *much > 0.0);
            let lifted = Lifted {
                day,
                name: name.unwrap_or_else(|| "Exercise".into()),
                reps,
                weight: much.map(|much| Heavy { much, unit }),
            };
            let is_first = pieces.is_empty();
            let at = |name: &str| {
                let at = row.moment(name).filter(|_| is_first);
                at.map(|at| clock(at.time()))
            };
            let more = Set::default()
                .maybe("routine", row.text("routine_name"))
                .maybe("from", at("started"))
                .maybe("until", at("ended"));
            pieces.push((Piece::Lifted(lifted), more));
        }
        if pieces.is_empty() {
            over.not(files::WORKOUTS, NOTHING_IN_IT);
            continue;
        }
        let sets = u32::try_from(pieces.len()).unwrap_or(u32::MAX);
        over.items.push(Item {
            keys: row.keys("workout/workout"),
            counts: vec![(files::WORKOUTS, 1), ("sets", sets)],
            is: Is::Pieces(pieces),
        });
    }
}

/// The day of the month a bill has kept from the start, also after a month that is too short.
fn began(row: &Row, next: Date, every: Every) -> Date {
    let anchor = row.whole("anchor").and_then(|day| i8::try_from(day).ok());
    let Some(anchor) = anchor.filter(|anchor| *anchor > next.day()) else {
        return next;
    };
    let step: Span = match every {
        Every::Month => 1.month(),
        Every::Year => 1.year(),
        _ => return next,
    };
    let months = std::iter::successors(next.checked_sub(step).ok(), |day| {
        day.checked_sub(step).ok()
    });
    let mut days = months
        .take(12)
        .filter_map(|day| Date::new(day.year(), day.month(), anchor).ok());
    days.next().unwrap_or(next)
}

fn of_money(app: &App, over: &mut Over) {
    over.left(app);
    let code = app
        .settings
        .get("settings")
        .and_then(|all| all.get("currency"));
    let code = code.and_then(Value::as_str).map(str::to_uppercase);
    let code = code.filter(|code| money::is_currency(code));
    let digits = money::digits(code.as_deref());
    over.currency.clone_from(&code);
    if let Some(code) = code {
        let keys = vec!["money/currency".into()];
        let currency = Piece::Currency(Currency { code });
        over.piece(keys, "currencies", currency, Set::default());
    }
    let accounts = Called::of(app, "account");
    let categories = Called::of(app, "category");
    for row in app.there("account") {
        let name = accounts.get(Some(&row.id));
        let began = row
            .whole("opening")
            .or_else(|| (!row.names.contains_key("opening")).then_some(0));
        let (Some(name), Some(began)) = (name, began) else {
            over.not(files::ACCOUNTS, UNREADABLE);
            continue;
        };
        let more = Set::default()
            .maybe("kind", row.text("kind"))
            .maybe("archived", row.is("archived").then_some("yes"));
        let keys = row.keys("money/account");
        let account = Piece::Account(Account { name, began });
        over.piece(keys, files::ACCOUNTS, account, more);
    }
    let mut paid: Vec<&Row> = app.there("entry").collect();
    paid.sort_by_key(|row| row.day("date"));
    let mut moved: BTreeSet<&str> = BTreeSet::new();
    for row in &paid {
        let (Some(account), Some(day), Some(amount)) = (
            accounts.get(row.text("account")),
            row.day("date"),
            row.whole("amount"),
        ) else {
            over.not(files::PAYMENTS, UNREADABLE);
            continue;
        };
        if moved.contains(row.id.as_str()) {
            continue;
        }
        // Moving money was two of them there, and is one here.
        let other = row.text("transfer").and_then(|both| {
            let is_other = |other: &&&Row| {
                other.id != row.id
                    && other.text("transfer") == Some(both)
                    && other.whole("amount") == amount.checked_neg()
                    && !moved.contains(other.id.as_str())
            };
            paid.iter().find(is_other)
        });
        let to = other.and_then(|other| accounts.get(other.text("account")));
        let mut keys = row.keys("money/entry");
        let (account, amount, to, many) = match (other, to) {
            (Some(other), Some(to)) => {
                moved.insert(&other.id);
                keys.extend(other.keys("money/entry"));
                if amount > 0 {
                    (to, -amount, Some(account), 2)
                } else {
                    (account, amount, Some(to), 2)
                }
            }
            _ => (account, amount, None, 1),
        };
        let paid = Paid {
            day,
            account,
            amount,
            what_for: categories.get(row.text("category")),
            note: row.own("note"),
            to,
        };
        over.items.push(Item {
            keys,
            counts: vec![(files::PAYMENTS, many)],
            is: Is::Pieces(vec![(Piece::Paid(paid), Set::default())]),
        });
    }
    for row in app.there("budget") {
        let category = row.text("category");
        let (Some(what_for), Some(a_month)) = (categories.get(category), row.whole("limit")) else {
            over.not(files::BUDGETS, UNREADABLE);
            continue;
        };
        let of = category.and_then(|id| app.one("category", id));
        let budget = Budget {
            what_for,
            a_month,
            colour: of.and_then(|of| of.colour("colour")),
        };
        let keys = row.keys("money/budget");
        over.piece(keys, files::BUDGETS, Piece::Budget(budget), Set::default());
    }
    of_categories(app, over);
    let goals = Called::of(app, "goal");
    for row in app.there("goal") {
        let (Some(name), Some(amount)) = (goals.get(Some(&row.id)), row.whole("target")) else {
            over.not(files::GOALS, UNREADABLE);
            continue;
        };
        let its = app
            .there("saving")
            .filter(|one| one.text("goal") == Some(&row.id));
        let its: Vec<(Option<Date>, i64)> = its
            .filter_map(|one| Some((one.day("date"), one.whole("amount")?)))
            .collect();
        let when = its.iter().filter_map(|(day, amount)| {
            Some(format!("{} {}", (*day)?, money::shown(*amount, digits)))
        });
        let more = Set::default()
            .maybe("colour", row.colour("colour"))
            .put_all("when", when);
        let goal = Goal {
            name,
            amount,
            saved: its.iter().map(|(_, amount)| amount).sum(),
        };
        over.piece(
            row.keys("money/goal"),
            files::GOALS,
            Piece::Goal(goal),
            more,
        );
    }
    for row in app.there("bill") {
        let (Some(name), Some(amount), Some(next)) =
            (row.own("name"), row.whole("amount"), row.day("next"))
        else {
            over.not(files::BILLS, UNREADABLE);
            continue;
        };
        if row.is("paused") {
            over.not(
                files::BILLS,
                "it was paused, and a bill can't be paused here",
            );
            continue;
        }
        let every = match row.text("every") {
            Some("week") => Every::Week,
            Some("2weeks") => Every::TwoWeeks,
            Some("year") => Every::Year,
            _ => Every::Month,
        };
        let bill = Bill {
            name,
            amount,
            account: accounts.get(row.text("account")).unwrap_or_default(),
            what_for: categories.get(row.text("category")),
            next,
            every,
        };
        let more = Set::default().put(money::ANCHOR, began(row, next, every));
        over.piece(
            row.keys("money/bill"),
            files::BILLS,
            Piece::Bill(bill),
            more,
        );
    }
}

/// Here one is only what something was for, so one that nothing was for has no place.
fn of_categories(app: &App, over: &mut Over) {
    let used: BTreeSet<&str> = ["entry", "budget", "bill"]
        .into_iter()
        .flat_map(|kind| app.there(kind))
        .filter_map(|row| row.text("category"))
        .collect();
    let unused = app
        .there("category")
        .filter(|row| !used.contains(row.id.as_str()));
    for _ in unused {
        over.not(
            "money categories",
            "nothing was ever paid for it, and here it comes with that",
        );
    }
}

/// They are pages of the notebook.
pub fn of_drawings(app: &App, over: &mut Over) {
    const PAD: &str = "Scratch pad";
    let mut called = Called::default();
    for row in app.there("page") {
        match drawings::strokes(row) {
            Ok(strokes) => {
                called.take(&row.id, row.text("name").unwrap_or(PAD));
                let path = vec![PAD.into(), called.by_id[&row.id].clone()];
                let page = super::pages::Page {
                    path: if path[0] == path[1] {
                        path[1..].to_vec()
                    } else {
                        path
                    },
                    about: Set::default(),
                    blocks: Vec::new(),
                    strokes,
                    written: None,
                };
                over.puts(row.keys("scratch-pad"), drawings::DRAWINGS, Is::Page(page));
            }
            Err(why) => over.not(drawings::DRAWINGS, why),
        }
    }
}
