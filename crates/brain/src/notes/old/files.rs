//! What an app of the old Bombers kept in its file before there were records, put as the records
//! would have it. The ids are also as the old Bombers makes them, so that a thing is known again
//! after it moved over there.

use jiff::Timestamp;
use serde_json::{Value, json};

use super::drawings;
use super::kept::{App, Names, Row};

pub const INVITE: &str = "invite";

pub const MOODS: &str = "moods";
pub const ENTRIES: &str = "days written down";
pub const EVENTS: &str = "events";
pub const TODOS: &str = "to-dos";
pub const HABITS: &str = "habits";
pub const HABIT_DAYS: &str = "habit days";
pub const FOODS: &str = "foods";
pub const MEALS: &str = "meals";
pub const WORKOUTS: &str = "workouts";
pub const ROUTINES: &str = "routines";
pub const ACCOUNTS: &str = "accounts";
pub const PAYMENTS: &str = "payments";
pub const BUDGETS: &str = "budgets";
pub const GOALS: &str = "savings goals";
pub const BILLS: &str = "bills";

/// What the user calls it. None for what is only a part of something else.
pub fn called(app: &str, kind: &str) -> Option<&'static str> {
    Some(match (app, kind) {
        ("moods", "mood") => MOODS,
        ("moods", "log") => ENTRIES,
        ("calendar", "event") => EVENTS,
        ("todo", "to-do") => TODOS,
        ("habits", "habit") => HABITS,
        ("habits", "day") => HABIT_DAYS,
        ("food", "food") => FOODS,
        ("food", "log") => MEALS,
        ("workout", "workout") => WORKOUTS,
        ("workout", "routine") => ROUTINES,
        ("money", "account") => ACCOUNTS,
        ("money", "entry") => PAYMENTS,
        ("money", "budget") => BUDGETS,
        ("money", "goal") => GOALS,
        ("money", "bill") => BILLS,
        _ => return None,
    })
}

pub fn read(app: &str, data: &Names) -> App {
    let mut to = App {
        settings: data.clone(),
        ..App::default()
    };
    match app {
        "moods" => moods(data, &mut to),
        "calendar" => calendar(data, &mut to),
        "todo" => todos(data, &mut to),
        "food" => food(data, &mut to),
        "habits" => habits(data, &mut to),
        "money" => money(data, &mut to),
        "workout" => workouts(data, &mut to),
        "weather" => list(data.get("places"), &[]).for_each(|row| to.puts("place", row)),
        "scratch-pad" => drawings::pages(data, &mut to),
        _ => {}
    }
    to
}

fn id_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(id)) => id.clone(),
        Some(Value::Number(id)) => id.to_string(),
        _ => String::new(),
    }
}

/// `renames` is how the file calls it, and how the records do. What isn't a thing at all comes
/// along with no names, so that it is counted.
fn row(value: &Value, renames: &[(&str, &str)]) -> Row {
    let mut names = value.as_object().cloned().unwrap_or_default();
    for (from, to) in renames {
        if let Some(value) = names.remove(*from) {
            names.insert((*to).into(), value);
        }
    }
    Row {
        id: id_of(names.get("id")),
        is_gone: false,
        names,
    }
}

fn list<'a>(all: Option<&'a Value>, renames: &'a [(&str, &str)]) -> impl Iterator<Item = Row> + 'a {
    let all: &[Value] = match all {
        None | Some(Value::Null) => &[],
        Some(Value::Array(all)) => all,
        Some(one) => std::slice::from_ref(one),
    };
    all.iter().enumerate().map(|(n, value)| {
        let mut row = row(value, renames);
        row.names.entry("order").or_insert(json!(n));
        row
    })
}

/// A link is a text in the records, and could be a number here.
fn link(row: &mut Row, name: &str) {
    if let Some(value) = row.names.get_mut(name) {
        *value = json!(id_of(Some(value)));
    }
}

fn moment(row: &mut Row, name: &str) {
    let at = row
        .whole(name)
        .and_then(|at| Timestamp::from_millisecond(at).ok());
    if let Some(at) = at {
        row.names.insert(name.into(), json!(at.to_string()));
    }
}

fn pairs(all: Option<&Value>) -> impl Iterator<Item = (&String, &Value)> {
    all.and_then(Value::as_object).into_iter().flatten()
}

fn moods(data: &Names, to: &mut App) {
    list(data.get("moods"), &[("color", "colour")]).for_each(|row| to.puts("mood", row));
    let mut order = 0;
    // Its days are in order, since their names are.
    for (day, of) in pairs(data.get("entries")) {
        for mut row in list(of.get("logs"), &[]) {
            let ids = row.names.remove("moodIds");
            let ids = ids.iter().filter_map(Value::as_array).flatten();
            let ids: Vec<Value> = ids.map(|id| json!(id_of(Some(id)))).collect();
            row.names.insert("moods".into(), Value::Array(ids));
            row.names.insert("day".into(), json!(day));
            row.names.insert("order".into(), json!(order));
            order += 1;
            to.puts("log", row);
        }
    }
}

fn calendar(data: &Names, to: &mut App) {
    match data.get("eventTypes") {
        // The ones it came with are only in the file once the user changed any.
        None => {
            for (id, name, colour) in [
                ("1", "Personal", "#4C9BE8"),
                ("2", "Work", "#E0795B"),
                ("3", "Birthday", "#E8B84C"),
                ("4", "Social", "#5BB85B"),
            ] {
                let is = json!({ "id": id, "name": name, "colour": colour });
                to.puts("type", row(&is, &[]));
            }
        }
        all => list(all, &[("color", "colour")]).for_each(|row| to.puts("type", row)),
    }
    for mut event in list(data.get("events"), &[("typeId", "type")]) {
        link(&mut event, "type");
        let names = event.names.remove("guestNames");
        let guests = event.names.remove("guests");
        for (person, reply) in pairs(guests.as_ref()) {
            let name = names.as_ref().and_then(|names| names.get(person));
            let is = json!({
                "id": format!("{}#{person}", event.id),
                "event": event.id,
                "person": person,
                "name": name,
                "reply": reply,
            });
            to.puts("guest", row(&is, &[]));
        }
        to.puts("event", event);
    }
    let renames = [("color", "colour"), ("typeName", "type")];
    list(data.get("invites"), &renames).for_each(|row| to.puts(INVITE, row));
}

fn todos(data: &Names, to: &mut App) {
    list(data.get("lists"), &[]).for_each(|row| to.puts("list", row));
    let renames = [("text", "title"), ("listId", "list"), ("doneAt", "done_at")];
    for mut todo in list(data.get("items"), &renames) {
        moment(&mut todo, "done_at");
        to.puts("to-do", todo);
    }
}

fn food(data: &Names, to: &mut App) {
    list(data.get("foods"), &[]).for_each(|row| to.puts("food", row));
    list(data.get("entries"), &[("foodId", "food")]).for_each(|row| to.puts("log", row));
}

fn taper(names: &mut Names, taper: Option<&Value>, before: &str) {
    for (name, value) in pairs(taper) {
        names.insert(format!("{before}{name}"), value.clone());
    }
}

fn habits(data: &Names, to: &mut App) {
    for mut habit in list(data.get("habits"), &[("color", "colour")]) {
        let id = habit.id.clone();
        let its = habit.names.remove("taper");
        taper(&mut habit.names, its.as_ref(), "taper_");
        let era = data.get("taperEras").and_then(|eras| eras.get(&id));
        if let Some(since) = era.and_then(|era| era.get("since")) {
            habit.names.insert("taper_since".into(), since.clone());
        }
        for (n, mut past) in list(era.and_then(|era| era.get("past")), &[]).enumerate() {
            let its = past.names.remove("taper");
            taper(&mut past.names, its.as_ref(), "");
            past.names.insert("habit".into(), json!(id));
            past.id = format!("{id}#era{n}");
            to.puts("taper", past);
        }
        let bind = data.get("binds").and_then(|binds| binds.get(&id));
        if let Some(app) = bind.and_then(|bind| bind.get("appId")) {
            habit.names.insert("bound_app".into(), app.clone());
        }
        let (done, counts) = (habit.names.remove("log"), habit.names.remove("counts"));
        let mut days: Vec<&String> = pairs(done.as_ref()).map(|(day, _)| day).collect();
        days.extend(pairs(counts.as_ref()).map(|(day, _)| day));
        days.sort();
        days.dedup();
        for day in days {
            let of = |all: &Option<Value>| all.as_ref().and_then(|all| all.get(day)).cloned();
            let is = json!({
                "id": format!("{id}#{day}"),
                "habit": id,
                "day": day,
                "done": of(&done),
                "count": of(&counts),
            });
            to.puts("day", row(&is, &[]));
        }
        to.puts("habit", habit);
    }
}

fn money(data: &Names, to: &mut App) {
    list(data.get("accounts"), &[]).for_each(|row| to.puts("account", row));
    list(data.get("categories"), &[("color", "colour")]).for_each(|row| to.puts("category", row));
    let renames = [("accountId", "account"), ("categoryId", "category")];
    for mut entry in list(data.get("entries"), &renames) {
        // Such as `e14`, by when it was written.
        let number = entry
            .id
            .trim_start_matches(|letter: char| !letter.is_ascii_digit());
        if let Ok(number) = number.parse::<u64>() {
            entry.names.insert("order".into(), json!(number));
        }
        to.puts("entry", entry);
    }
    for (category, limit) in pairs(data.get("budgets")) {
        let is = json!({ "id": category, "category": category, "limit": limit });
        to.puts("budget", row(&is, &[]));
    }
    for mut goal in list(data.get("goals"), &[("color", "colour")]) {
        let saved = goal.names.remove("saved");
        for (n, mut saving) in list(saved.as_ref(), &[]).enumerate() {
            saving.names.insert("goal".into(), json!(goal.id));
            if saving.id.is_empty() {
                saving.id = format!("{}#{n}", goal.id);
            }
            to.puts("saving", saving);
        }
        to.puts("goal", goal);
    }
    list(data.get("bills"), &renames).for_each(|row| to.puts("bill", row));
}

const EXERCISE: [(&str, &str); 3] = [
    ("repMin", "rep_min"),
    ("repMax", "rep_max"),
    ("stepUnit", "step_unit"),
];

fn workouts(data: &Names, to: &mut App) {
    // By its id, whether it is only in the library, only in a routine or only in what was done.
    let mut names: Vec<(String, Row)> = Vec::new();
    let mut knows = |id: &str, row: &Row| {
        if !id.is_empty() && !names.iter().any(|(one, _)| one == id) {
            names.push((id.into(), row.clone()));
        }
    };
    for (id, value) in pairs(data.get("exercises")) {
        let mut exercise = row(value, &EXERCISE);
        exercise.id.clone_from(id);
        knows(id, &exercise);
    }
    let program = data.get("program");
    let days = program.and_then(|program| program.get("days"));
    let days: Vec<String> = days.and_then(Value::as_array).map_or(Vec::new(), |days| {
        days.iter().map(|day| id_of(Some(day))).collect()
    });
    for mut routine in list(program.and_then(|program| program.get("routines")), &[]) {
        let on = days.iter().enumerate().take(7);
        let on = on.filter(|(_, id)| !id.is_empty() && **id == routine.id);
        let on: Vec<usize> = on.map(|(day, _)| day).collect();
        routine.names.insert("days".into(), json!(on));
        let exercises = routine.names.remove("exercises");
        for (n, mut one) in list(exercises.as_ref(), &EXERCISE).enumerate() {
            knows(&one.id, &one);
            one.names.insert("exercise".into(), json!(one.id));
            one.names.insert("routine".into(), json!(routine.id));
            one.id = format!("{}#{n}", routine.id);
            to.puts("routine-exercise", one);
        }
        to.puts("routine", routine);
    }
    let renames = [
        ("routineId", "routine"),
        ("routineName", "routine_name"),
        ("startedAt", "started"),
        ("endedAt", "ended"),
    ];
    for mut workout in list(data.get("history"), &renames) {
        moment(&mut workout, "started");
        moment(&mut workout, "ended");
        let exercises = workout.names.remove("exercises");
        for (block, one) in list(exercises.as_ref(), &[]).enumerate() {
            knows(&one.id, &one);
            for (n, mut set) in list(one.names.get("sets"), &[]).enumerate() {
                let more = json!({
                    "workout": workout.id,
                    "exercise": one.id,
                    "exercise_name": one.names.get("name"),
                    "block": block,
                    "order": n,
                });
                set.names
                    .extend(more.as_object().cloned().unwrap_or_default());
                set.id = format!("{}#{block}.{n}", workout.id);
                to.puts("set", set);
            }
        }
        to.puts("workout", workout);
    }
    for (n, (id, mut exercise)) in names.into_iter().enumerate() {
        exercise.names.insert("order".into(), json!(n));
        exercise.id = id;
        to.puts("exercise", exercise);
    }
}
