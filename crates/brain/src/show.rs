//! How the list looks in a terminal.

use shared::{Chosen, Do, Found, Takes, Thing};

const APART: usize = 3;

fn table(rows: Vec<Vec<String>>) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let long = |text: &str| text.chars().count();
    let wide: Vec<usize> = (0..columns)
        .map(|at| {
            let cells = rows.iter().filter_map(|row| row.get(at));
            cells.map(|cell| long(cell)).max().unwrap_or(0)
        })
        .collect();
    let lines = rows.iter().map(|row| {
        let cells = row.iter().zip(&wide);
        let line: String = cells
            .map(|(cell, wide)| format!("{cell}{}", " ".repeat(wide + APART - long(cell))))
            .collect();
        format!("{}\n", line.trim_end())
    });
    lines.collect()
}

fn key(chosen: &Chosen, what: &Do) -> String {
    let key = chosen.key_of(what);
    key.map(|key| key.shown()).unwrap_or_default()
}

fn now(thing: &Thing, chosen: &Chosen) -> String {
    let Some(value) = chosen.values.get(&thing.id) else {
        return String::new();
    };
    let value = value.to_string();
    let named = thing.choices().iter().find(|choice| choice.id == value);
    named.map_or(value, |choice| choice.name.clone())
}

pub fn all(list: &[Thing], chosen: &Chosen) -> String {
    let rows = list.iter().map(|thing| {
        let does = Do::new(&thing.id);
        vec![
            thing.id.clone(),
            thing.name.clone(),
            now(thing, chosen),
            key(chosen, &does),
        ]
    });
    table(rows.collect())
}

/// One thing: what it can be, with a mark by what it is.
pub fn one(thing: &Thing, chosen: &Chosen) -> String {
    if let Takes::Number { least, most } = thing.takes {
        let now = now(thing, chosen);
        return format!("{}: {now}, from {least} to {most}\n", thing.name);
    }
    let value = chosen.values.get(&thing.id).map(ToString::to_string);
    let choices = thing.choices().iter().map(|choice| {
        let is_now = value.as_deref() == Some(choice.id.as_str());
        let does = Do::new(&thing.id).with(&choice.id);
        vec![
            format!("{} {}", if is_now { "*" } else { " " }, choice.id),
            choice.name.clone(),
            key(chosen, &does),
        ]
    });
    let mut shown = table(choices.collect());
    for (app, own) in chosen.themes.iter().filter(|_| thing.for_app) {
        shown += &format!("{own} for {app}\n");
    }
    shown
}

pub fn found(found: &[Found], chosen: &Chosen) -> String {
    let rows = found.iter().map(|found| {
        let does = found.does();
        let above = found.choice.map(|_| found.thing.name.clone());
        vec![
            does.to_string(),
            found.name().to_owned(),
            above.unwrap_or_default(),
            key(chosen, &does),
        ]
    });
    table(rows.collect())
}

/// What a setting is, once it was changed.
pub fn changed(thing: &Thing, what: &Do) -> String {
    let with = what.with.as_deref().unwrap_or_default();
    let named = thing.choices().iter().find(|choice| choice.id == with);
    let with = named.map_or(with, |choice| &choice.name);
    match &what.for_app {
        Some(app) => format!("{} for {app}: {with}\n", thing.name),
        None => format!("{}: {with}\n", thing.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_line_up_and_lines_have_no_tail() {
        let row = |cells: &[&str]| cells.iter().map(|cell| (*cell).to_owned()).collect();
        let shown = table(vec![
            row(&["home", "Home", ""]),
            row(&["theme", "Theme", "Nord"]),
        ]);
        assert_eq!(shown, "home    Home\ntheme   Theme   Nord\n");
    }
}
