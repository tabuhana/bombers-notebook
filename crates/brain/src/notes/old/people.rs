//! The people of the old Bombers. Here a person is a section at the top like any other, and one
//! the user has already is the same: what is new goes in with what is there.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::SystemTime;

use jiff::civil::{Date, DateTime};
use shared::Lock;
use termina_core::{Id, Is as Found, Said, Turn};

use super::kept::{ITSELF, Old, Row};
use super::pages::{APART, blocks};
use super::parts::{Called, Is, Item, Over};
use super::{No, last};
use crate::notes::book::{Book, part_of};
use crate::notes::pages::links_to;
use crate::notes::set::Set;
use crate::notes::units::Units;

pub const PEOPLE: &str = "people";
const ROWS: &str = "lists and lines about people";
const PAGES: &str = "pages about people";
const PICTURES: &str = "pictures of people";
const TIES: &str = "ties between people";
const NAMES: &str = "names of ties between people";
const NO_PLACE: &str = "there is no place for them yet";

/// What is said of a person, by the names it has in the records.
const ABOUT: [&str; 11] = [
    "nickname",
    "pronouns",
    "birthday",
    "location",
    "country",
    "timezone",
    "met",
    "passed_on",
    "username",
    "colour",
    "relationship",
];

pub struct Person {
    path: Vec<String>,
    about: Vec<(String, String)>,
    /// Each is a section in it, with a piece for each.
    rows: Vec<(String, Vec<String>)>,
    /// Of its page.
    blocks: Vec<String>,
    /// None is now.
    began: Option<SystemTime>,
    page_written: Option<SystemTime>,
}

/// `folder` has a folder for each of them.
pub fn all(folder: &Path, old: &Old, over: &mut Over) {
    let app = old.app(ITSELF);
    let names = Called::of(app, "person");
    let folders = Called::of(app, "person-folder");
    let relationships = Called::of(app, "relationship");
    for row in app.there("person") {
        let Some(name) = names.get(Some(&row.id)) else {
            over.not(PEOPLE, "it isn't whole in there");
            continue;
        };
        for one in ["avatar_file", "banner_file"] {
            if row.text(one).is_some() {
                over.waits(row.keys(&format!("person-{one}")), PICTURES, NO_PLACE);
            }
        }
        let mut about = Vec::new();
        let mut says = |name: &str, value: &str| about.push((name.to_owned(), value.to_owned()));
        for name in ABOUT {
            let said = row.own(name);
            let said = match name {
                "relationship" => said.map(|id| relationships.get(Some(&id)).unwrap_or(id)),
                _ => said,
            };
            if let Some(said) = said {
                says(&name.replace('_', " "), &said);
            }
        }
        if let Some(folder) = folders.get(row.text("folder")) {
            says("folder", &folder);
        }
        for name in ["me", "deceased"].into_iter().filter(|name| row.is(name)) {
            says(name, "yes");
        }

        let is_theirs = |one: &&Row| one.text("person") == Some(&row.id);
        let mut rows: Vec<(String, Vec<String>)> = Vec::new();
        let mut in_order: Vec<&Row> = app.there("person-row").filter(is_theirs).collect();
        in_order.sort_by_key(|one| one.whole("order"));
        for one in in_order {
            let mut said: Vec<String> = one.texts("tags").map(|tag| tag.trim().into()).collect();
            said.extend(one.own("text"));
            said.retain(|one| !one.is_empty());
            // It asks for one from the start, and most were never filled in.
            if !said.is_empty() {
                rows.push((one.own("label").unwrap_or_else(|| "About".into()), said));
            }
        }
        let accounts = app.there("account").filter(is_theirs).map(|one| {
            let said = ["service", "handle", "url"].map(|name| one.text(name));
            said.into_iter().flatten().collect::<Vec<_>>().join(" ")
        });
        let accounts: Vec<String> = accounts.filter(|one| !one.is_empty()).collect();
        if !accounts.is_empty() {
            rows.push(("Accounts".into(), accounts));
        }

        let (blocks, page_written) = page(folder, row, over);
        let mut counts = vec![(PEOPLE, 1)];
        if !rows.is_empty() {
            counts.push((ROWS, u32::try_from(rows.len()).unwrap_or(u32::MAX)));
        }
        if !blocks.is_empty() {
            counts.push((PAGES, 1));
        }
        let mut path = vec![name];
        if part_of(&path).is_some() {
            path.insert(0, APART.into());
        }
        let is = Is::Person(Person {
            path,
            about,
            rows,
            blocks,
            began: row.own("created").and_then(|at| moment(&at)),
            page_written,
        });
        let keys = row.keys("person");
        over.items.push(Item { keys, counts, is });
    }
    for row in app.there("photo") {
        over.waits(row.keys("photo"), PICTURES, NO_PLACE);
    }
    for row in app.there("tie") {
        let key = |name: &str| row.text(name).map(|id| format!("person/{id}"));
        let (Some(one), Some(other)) = (key("a"), key("b")) else {
            over.not(TIES, "it isn't whole in there");
            continue;
        };
        let ends = [one, other];
        over.puts(row.keys("tie"), TIES, Is::Tie(ends.clone()));
        if let Some(name) = row.own("label") {
            over.puts(row.keys("tie-name"), NAMES, Is::TieName(ends, name));
        }
    }
}

/// The records have it without a zone, and it is the one of the whole world.
fn moment(at: &str) -> Option<SystemTime> {
    let at: DateTime = at.trim_end_matches('Z').parse().ok()?;
    Some(at.in_tz("UTC").ok()?.timestamp().into())
}

/// What is on a person's page, and when that was.
fn page(folder: &Path, row: &Row, over: &mut Over) -> (Vec<String>, Option<SystemTime>) {
    let nothing = (Vec::new(), None);
    // By the id it had before there were records, or else the one it has in them.
    let ids = [row.text("old_id"), Some(row.id.as_str())];
    for id in ids.into_iter().flatten() {
        // An id that leads somewhere else is none.
        if !id
            .chars()
            .all(|letter| letter.is_alphanumeric() || "-_".contains(letter))
        {
            continue;
        }
        let file = folder.join(id).join("page.md");
        match fs::read_to_string(&file) {
            Ok(text) => {
                let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
                let written = file.metadata().and_then(|file| file.modified()).ok();
                return (blocks(&text), written);
            }
            Err(why) if why.kind() == ErrorKind::NotFound => {}
            Err(_) => {
                over.not(PAGES, "it can't be read");
                return nothing;
            }
        }
    }
    nothing
}

fn are_there(turn: &Turn, ends: [Id; 2]) -> Result<(), No> {
    for end in ends {
        if turn.look(end)?.is_none() {
            return Err("you have thrown one of them away here".into());
        }
    }
    Ok(())
}

/// Links the two.
pub fn tie(turn: &mut Turn, [one, other]: [Id; 2]) -> Result<Id, No> {
    are_there(turn, [one, other])?;
    turn.link(one, other)?;
    Ok(one)
}

/// A line on both pages, as Termina has no name for a link. It was one word for both of them there
/// and nothing said whose it was, so here it is only what stood there: `sister: [[Anna]]`.
pub fn name_tie(turn: &mut Turn, today: Date, name: &str, ends: [Id; 2]) -> Result<Id, No> {
    are_there(turn, ends)?;
    let lock = Lock::default();
    let book = Book {
        things: turn,
        lock: &lock,
        today,
        coin: None,
        units: &Units::default(),
    };
    let [one, other] = links_to(&book, ends)?.ok_or("one of them has no page")?;
    let mut made = Vec::new();
    for (page, to) in [(ends[0], other), (ends[1], one)] {
        let line = Set::text(format!("{name}: [[{to}]]"));
        if said_in(turn, page)?.contains(&line) {
            continue;
        }
        if let Err(why) = add(turn, page, line, &mut made) {
            for one in made {
                turn.delete(one)?;
            }
            return Err(why);
        }
    }
    Ok(ends[0])
}

/// Its section. Only adds: what the user has said of them already isn't said again.
pub fn person_of(turn: &mut Turn, person: &Person) -> Result<Id, No> {
    let path: Vec<&str> = person.path.iter().map(String::as_str).collect();
    let mut made = Vec::new();
    let there = turn.section_id(&path)?;
    let id = match there {
        Some(id) => id,
        None => turn.section(&path)?,
    };
    if there.is_none() {
        made.push(id);
    }
    let wrote = fill(turn, id, person, &mut made);
    turn.written(None);
    if let Err(why) = wrote {
        // What is inside goes before what it is in.
        for one in made.into_iter().rev() {
            turn.delete(one)?;
        }
        return Err(why);
    }
    Ok(id)
}

fn fill(turn: &mut Turn, id: Id, person: &Person, made: &mut Vec<Id>) -> Result<(), No> {
    let before = said_in(turn, id)?;
    turn.written(person.began);
    let is_new = |(name, value): &&(String, String)| {
        let mut said = before.iter().flat_map(|set| set.all(name));
        !said.any(|one| one == value)
    };
    let about = person.about.iter().filter(is_new);
    let about = about.fold(Set::default(), |set, (name, value)| set.put(name, value));
    if !about.is_empty() {
        add(turn, id, about, made)?;
    }
    for (label, all) in &person.rows {
        let mut path: Vec<&str> = person.path.iter().map(String::as_str).collect();
        path.push(label);
        let row = match turn.section_id(&path)? {
            Some(row) => row,
            None => {
                let row = turn.section(&path)?;
                made.push(row);
                row
            }
        };
        let mut there = said_in(turn, row)?;
        for one in all.iter().map(Set::text) {
            if !there.contains(&one) {
                there.push(one.clone());
                add(turn, row, one, made)?;
            }
        }
    }
    turn.written(person.page_written);
    for block in person.blocks.iter().map(Set::text) {
        if !before.contains(&block) {
            add(turn, id, block, made)?;
        }
    }
    Ok(())
}

fn said_in(turn: &Turn, id: Id) -> Result<Vec<Set>, No> {
    let inside = turn.under(Some(id), false)?.into_iter();
    let said = inside.filter_map(|one| match &one.is {
        Found::Piece(said) => Some(Set::of(said)),
        _ => None,
    });
    Ok(said.collect())
}

fn add(turn: &mut Turn, above: Id, set: Set, made: &mut Vec<Id>) -> Result<(), No> {
    let said: Said = set.clone().said();
    let id = turn.add(last(Some(above)), &said, None)?;
    made.push(id);
    match turn.look(id)?.map(|one| one.is) {
        Some(Found::Piece(there)) if Set::of(&there) == set => Ok(()),
        _ => Err("it came out different".into()),
    }
}
