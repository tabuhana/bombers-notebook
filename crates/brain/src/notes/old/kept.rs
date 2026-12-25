//! What the Bombers from before kept on this PC. It is only ever read, since it goes on being used:
//! its records are copied first, and it is the copy that is opened.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::LazyLock;
use std::thread;
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use rusqlite::Connection;
use serde_json::{Map, Value};
use shared::Colour;

use super::files;
use crate::notes::book::Trouble;
use crate::notes::set;

/// Its newest things can still be in the second one.
const RECORDS: [&str; 2] = ["records.db", "records.db-wal"];
const TRIES: u32 = 20;
const BETWEEN: Duration = Duration::from_millis(150);
/// An app that has one of these keeps everything in the records, and its file is only how it was
/// before that.
const CARRIED: &str = "carry";

const APPS: [&str; 10] = [
    "calendar",
    "food",
    "habits",
    "money",
    "moods",
    "pomodoro",
    "scratch-pad",
    "todo",
    "weather",
    "workout",
];
/// What belongs to no app, such as the people.
pub const ITSELF: &str = "bombers";

pub type Names = Map<String, Value>;

/// One thing, by the names the records have for what is in it.
#[derive(Debug, Clone, Default)]
pub struct Row {
    /// What others know it by.
    pub id: String,
    /// It was thrown away there. Something else can still speak of it.
    pub is_gone: bool,
    pub names: Names,
}

impl Row {
    /// Nothing when it is empty.
    pub fn text(&self, name: &str) -> Option<&str> {
        let text = self.names.get(name)?.as_str()?.trim();
        (!text.is_empty()).then_some(text)
    }

    pub fn own(&self, name: &str) -> Option<String> {
        self.text(name).map(Into::into)
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        self.names.get(name)?.as_f64()
    }

    /// A count, or an amount of money.
    pub fn whole(&self, name: &str) -> Option<i64> {
        let value = self.names.get(name)?;
        let number = || value.as_f64().filter(|number| number.fract() == 0.0);
        value
            .as_i64()
            .or_else(|| number().map(|number| number as i64))
    }

    pub fn count(&self, name: &str) -> Option<u32> {
        self.whole(name)?.try_into().ok()
    }

    pub fn is(&self, name: &str) -> bool {
        self.names.get(name).and_then(Value::as_bool) == Some(true)
    }

    pub fn day(&self, name: &str) -> Option<Date> {
        self.text(name)?.parse().ok()
    }

    pub fn time(&self, name: &str) -> Option<Time> {
        set::time(self.text(name)?)
    }

    pub fn moment(&self, name: &str) -> Option<DateTime> {
        let at: Timestamp = self.text(name)?.parse().ok()?;
        Some(TimeZone::system().to_datetime(at))
    }

    pub fn colour(&self, name: &str) -> Option<Colour> {
        self.text(name)?.parse().ok()
    }

    pub fn all(&self, name: &str) -> impl Iterator<Item = &Value> {
        let all = self.names.get(name).and_then(Value::as_array);
        all.into_iter().flatten()
    }

    pub fn texts(&self, name: &str) -> impl Iterator<Item = &str> {
        self.all(name).filter_map(Value::as_str)
    }

    /// What it goes by in the ledger: both the record's own id and the one from before there were
    /// records, so that it is known again whichever it is found by.
    pub fn keys(&self, kind: &str) -> Vec<String> {
        let ids = [Some(self.id.as_str()), self.text("old_id")];
        let ids = ids.into_iter().flatten().filter(|id| !id.is_empty());
        let mut keys: Vec<String> = ids.map(|id| format!("{kind}/{id}")).collect();
        keys.dedup();
        keys
    }
}

/// Of one app, by kind.
#[derive(Debug, Default)]
pub struct App {
    rows: BTreeMap<String, Vec<Row>>,
    /// What it kept in its file and has no records of, such as its settings.
    pub settings: Names,
    /// How many are only in the file, though the app has moved on to records. It was thrown away
    /// since, or never got there, and nothing says which.
    pub left: BTreeMap<&'static str, u32>,
}

impl App {
    pub fn of(settings: Names) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    /// Also what is gone. In the order they were in there.
    pub fn all(&self, kind: &str) -> impl Iterator<Item = &Row> {
        self.rows.get(kind).into_iter().flatten()
    }

    pub fn there(&self, kind: &str) -> impl Iterator<Item = &Row> {
        self.all(kind).filter(|row| !row.is_gone)
    }

    pub fn one(&self, kind: &str, id: &str) -> Option<&Row> {
        self.all(kind).find(|row| row.id == id)
    }

    pub fn puts(&mut self, kind: &str, row: Row) {
        self.rows.entry(kind.into()).or_default().push(row);
    }

    fn sort(&mut self) {
        for rows in self.rows.values_mut() {
            let order = |row: &Row| row.number("order").or_else(|| row.number("seq"));
            let order = |row: &Row| order(row).unwrap_or(f64::MAX);
            rows.sort_by(|one, other| order(one).total_cmp(&order(other)));
        }
    }
}

#[derive(Debug, Default)]
pub struct Old {
    apps: BTreeMap<String, App>,
    /// Files that are there and can't be read, with why.
    pub unread: Vec<(String, String)>,
}

impl Old {
    pub fn app(&self, name: &str) -> &App {
        static NONE: LazyLock<App> = LazyLock::new(App::default);
        self.apps.get(name).unwrap_or(&NONE)
    }
}

enum File {
    Missing,
    Empty,
    Unread(String),
    Is(Names),
}

/// `work` is a folder of our own, for the copy.
pub fn read(folder: &Path, work: &Path) -> Result<Old, Trouble> {
    let mut old = Old::default();
    let is_there = copy(&folder.join("records"), work)?;
    if is_there {
        // Without knowing what is in them, an old file could be taken for the newest.
        records(&work.join(RECORDS[0]), &mut old.apps)
            .map_err(|why| format!("The records of the old Bombers can't be read: {why}"))?;
    }
    for name in APPS {
        let file = file(&folder.join("apps").join(name).join("state.json"));
        let mut before = App::default();
        match file {
            File::Missing | File::Empty => {}
            File::Unread(why) => old.unread.push((name.into(), why)),
            File::Is(data) => before = files::read(name, &data),
        }
        let app = old.apps.entry(name.into()).or_default();
        if app.there(CARRIED).next().is_none() {
            *app = before;
        } else {
            app.left = left(name, app, &before);
            app.settings = before.settings;
            // An invite was never a record.
            if let Some(invites) = before.rows.remove(files::INVITE) {
                app.rows.insert(files::INVITE.into(), invites);
            }
        }
        app.sort();
    }
    Ok(old)
}

fn left(name: &str, app: &App, before: &App) -> BTreeMap<&'static str, u32> {
    let mut left = BTreeMap::new();
    for (kind, rows) in &before.rows {
        let Some(what) = files::called(name, kind) else {
            continue;
        };
        let is_known = |row: &&Row| app.all(kind).any(|one| one.text("old_id") == Some(&row.id));
        let count = rows.len() - rows.iter().filter(is_known).count();
        if count > 0 {
            left.insert(what, u32::try_from(count).unwrap_or(u32::MAX));
        }
    }
    left
}

fn file(path: &Path) -> File {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(why) if why.kind() == ErrorKind::NotFound => return File::Missing,
        Err(why) => return File::Unread(why.to_string()),
    };
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return File::Empty;
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(all) => match all.pointer("/state/data") {
            Some(Value::Object(data)) if data.is_empty() => File::Empty,
            Some(Value::Object(data)) => File::Is(data.clone()),
            _ => File::Unread("It isn't what an app of the old Bombers writes".into()),
        },
        Err(why) => File::Unread(why.to_string()),
    }
}

type Bytes = [Option<Vec<u8>>; 2];

/// Whether there are any. The old Bombers can be writing them meanwhile, so they count only once
/// they are the same two times in a row.
fn copy(from: &Path, to: &Path) -> Result<bool, Trouble> {
    let both = || -> Result<Bytes, Trouble> {
        let one = |name: &str| match fs::read(from.join(name)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(why) if why.kind() == ErrorKind::NotFound => Ok(None),
            Err(why) => Err(Trouble(format!(
                "The records of the old Bombers can't be read: {why}"
            ))),
        };
        Ok([one(RECORDS[0])?, one(RECORDS[1])?])
    };
    let mut before = both()?;
    for _ in 0..TRIES {
        thread::sleep(BETWEEN);
        let now = both()?;
        if now != before {
            before = now;
            continue;
        }
        if now[0].is_none() {
            return Ok(false);
        }
        for (name, bytes) in RECORDS.iter().zip(&now) {
            if let Some(bytes) = bytes {
                let wrote = fs::write(to.join(name), bytes);
                wrote.map_err(|why| format!("The old records couldn't be copied: {why}"))?;
            }
        }
        return Ok(true);
    }
    Err("The old Bombers was busy writing. It is tried again the next time Bombers starts".into())
}

fn records(file: &Path, apps: &mut BTreeMap<String, App>) -> Result<(), String> {
    let say = |why: rusqlite::Error| why.to_string();
    let db = Connection::open(file).map_err(say)?;
    let is_whole = db.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0));
    let is_whole = is_whole.map_err(say)?;
    if is_whole != "ok" {
        return Err(is_whole);
    }
    let all = "SELECT schemas.name, records.id, records.data, records.binned_at IS NOT NULL \
               FROM records JOIN schemas ON schemas.id = records.schema ORDER BY records.n";
    let mut all = db.prepare(all).map_err(say)?;
    let all = all.query_map([], |row| {
        let of: (String, String, String, bool) =
            (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
        Ok(of)
    });
    for one in all.map_err(say)? {
        let (kind, id, data, is_gone) = one.map_err(say)?;
        let (app, kind) = kind.split_once('/').unwrap_or((ITSELF, &kind));
        // One that isn't what it should be says nothing, and is counted with what can't be read.
        let names = match serde_json::from_str(&data) {
            Ok(Value::Object(names)) => names,
            _ => Names::new(),
        };
        let row = Row { id, is_gone, names };
        apps.entry(app.into()).or_default().puts(kind, row);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_missing_or_empty_or_filled_or_cant_be_read() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        assert!(matches!(file(&path), File::Missing));
        for (said, is) in [
            ("", "empty"),
            (" \n", "empty"),
            (r#"{"state":{"data":{}},"version":1}"#, "empty"),
            (r#"{"state":{"data":{"items":[]}},"version":1}"#, "filled"),
            (r#"{"state":{"data":{"items":["#, "unread"),
            (r#"{"items":[]}"#, "unread"),
            ("\0\0\0\0", "unread"),
        ] {
            fs::write(&path, said).unwrap();
            let found = match file(&path) {
                File::Missing => "missing",
                File::Empty => "empty",
                File::Unread(_) => "unread",
                File::Is(_) => "filled",
            };
            assert_eq!(found, is, "{said:?}");
        }
    }

    #[test]
    fn records_that_are_broken_stop_it_and_none_at_all_dont() {
        let (old, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        assert!(read(old.path(), work.path()).is_ok());
        let folder = old.path().join("records");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(RECORDS[0]), "not a store of records at all").unwrap();
        assert!(read(old.path(), work.path()).is_err());
    }
}
