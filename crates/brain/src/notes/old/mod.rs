//! Brings over what the Bombers from before kept on this PC, before any part reads or writes. That
//! Bombers goes on being used, so nothing of it is ever changed, and what is new there comes over
//! the next time.
//!
//! Only adds. A list beside the user's notes says what is over, so nothing comes twice, also when
//! the user has thrown it away here.

mod chosen;
mod drawings;
mod files;
mod games;
mod kept;
mod pages;
mod parts;
mod people;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use jiff::civil::Date;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use shared::parts::{Budget, Currency, FoodGoal, FoodKind, Goal, Habit, Kept, MONEY, Mood, Piece};
use shared::{Home, Lock};
use termina_core::{Id, Is as Found, Order, Said, Spot, Things, Turn, handle};

use super::book::{Book, Trouble, Write};
use super::pages::draw;
use super::set::Set;
use super::units::Units;
use super::{habits, money};
pub use chosen::{Chosen, Here};
pub use games::saves;
use parts::{Is, Item};

/// Beside the user's notes, so that it goes wherever they go.
const LEDGER: &str = "from-old-bombers.json";
/// As it will be once the notes are saved.
const NEXT: &str = "from-old-bombers.next";
/// The notes as they were before anything came over. Only one, and only the first time.
const BEFORE: &str = "before-old-bombers.db";

/// In place of an id, for a setting and what a game had saved.
const NOT_IN_THE_NOTES: &str = "not in the notes";

const THERE: &str = "there is already one here with that name";

/// None when this PC has none.
pub fn folder(home: &Home) -> Option<PathBuf> {
    // A test never sees the user's own.
    if !home.is_the_usual() {
        return Some(home.folder.join("old")).filter(|folder| folder.is_dir());
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Device {
        data_root: Option<PathBuf>,
    }
    let settings = PathBuf::from(std::env::var_os("APPDATA")?).join("com.taboo.bombers");
    let settings = fs::read(settings.join("config.json")).ok()?;
    let device: Device = serde_json::from_slice(&settings).ok()?;
    device.data_root.filter(|folder| folder.is_dir())
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Count {
    /// All there are in the old one, now.
    pub found: u32,
    pub came: u32,
    /// Another time before.
    pub was_over: u32,
    /// Why, and how many.
    pub nots: BTreeMap<String, u32>,
}

/// Only counts. It never has a word of the user's in it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub all: BTreeMap<String, Count>,
    /// Apps of the old one whose file is there and can't be read.
    pub unread: BTreeMap<String, String>,
    /// The notes that were here before were copied first.
    pub is_copied: bool,
}

impl Report {
    fn count(&mut self, what: &str) -> &mut Count {
        self.all.entry(what.into()).or_default()
    }

    fn not(&mut self, what: &str, why: &str, many: u32) {
        let count = self.count(what);
        count.found += many;
        *count.nots.entry(why.into()).or_default() += many;
    }

    pub fn came(&self) -> u32 {
        self.all.values().map(|count| count.came).sum()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (what, count) in &self.all {
            let Count { found, came, .. } = count;
            write!(f, "{what}: {found} found, {came} came over")?;
            if count.was_over > 0 {
                write!(f, ", {} were over already", count.was_over)?;
            }
            for (why, many) in &count.nots {
                write!(f, "; {many} not, because {why}")?;
            }
            writeln!(f)?;
        }
        for (app, why) in &self.unread {
            writeln!(f, "{app} can't be read: {why}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Ledger {
    /// What each thing went by, and its id here.
    came: BTreeMap<String, String>,
    /// What was found and not taken, as there is no place for it yet. The Bombers that has one
    /// brings it like anything new, and takes it out of here.
    #[serde(default)]
    waits: BTreeSet<String>,
    /// Of the last time anything came.
    last: Report,
}

impl Ledger {
    /// One that can't be read stops it all: without it everything would come twice.
    fn read(file: &Path) -> Result<Option<Self>, Trouble> {
        let trouble = |why: String| {
            format!("The list of what came from the old Bombers can't be read: {why}")
        };
        match fs::read(file) {
            Ok(bytes) => {
                let ledger = serde_json::from_slice(&bytes);
                Ok(Some(ledger.map_err(|why| trouble(why.to_string()))?))
            }
            Err(why) if why.kind() == ErrorKind::NotFound => Ok(None),
            Err(why) => Err(trouble(why.to_string()).into()),
        }
    }

    fn write(&self, file: &Path) -> Result<(), Trouble> {
        let bytes = serde_json::to_vec(self).map_err(|why| why.to_string())?;
        let write = || {
            let mut to = fs::File::create(file)?;
            std::io::Write::write_all(&mut to, &bytes)?;
            to.sync_all()
        };
        Ok(write().map_err(|why| cant_write(&why))?)
    }

    /// Whether anything of it was ever put there.
    fn is_in_the_notes(&self) -> bool {
        self.came.values().any(|id| id.parse::<Id>().is_ok())
    }

    fn id(&self, keys: &[String]) -> Option<&String> {
        keys.iter().find_map(|key| self.came.get(key))
    }
}

fn cant_write(why: &std::io::Error) -> String {
    format!("The list of what came from the old Bombers can't be written: {why}")
}

/// Everything there is that isn't here yet, all of it or nothing. `notes` is the user's file.
pub fn bring(
    old: &Path,
    notes: &Path,
    here: &Here,
    today: Date,
) -> Result<(Report, Chosen), Trouble> {
    let beside = notes.parent().ok_or("The notes are in no folder")?;
    let made = fs::create_dir_all(beside);
    made.map_err(|why| format!("The folder for the notes couldn't be made: {why}"))?;
    let mut ledger = settled(beside, notes)?;

    let work = Work::new(beside)?;
    let kept = kept::read(old, &work.0)?;
    let mut over = parts::all(&kept, today);
    pages::all(&old.join("notebook"), &mut over);
    parts::of_drawings(kept.app("scratch-pad"), &mut over);
    // After the notes, which only go where nothing is yet.
    people::all(&old.join("people"), &kept, &mut over);
    let chosen = chosen::all(&kept, here, &mut over);

    let mut report = Report::default();
    report.unread.extend(kept.unread);
    let is_over = |key: &str| ledger.came.contains_key(key);
    games::all(
        &old.join("games"),
        beside,
        is_over,
        &mut over,
        &mut report.unread,
    );
    for (what, why, many) in &over.nots {
        report.not(what, why, *many);
    }
    let waits = over.waits.into_iter();
    let waits = waits.filter(|key| !ledger.came.contains_key(key)).collect();
    let waited = std::mem::replace(&mut ledger.waits, waits);
    let is_changed = ledger.waits != waited;
    let next = beside.join(NEXT);
    let keep = || fs::rename(&next, beside.join(LEDGER)).map_err(|why| cant_write(&why));

    let mut new = Vec::new();
    for item in over.items {
        if let Some(id) = ledger.id(&item.keys).cloned() {
            for (what, many) in &item.counts {
                let count = report.count(what);
                count.found += many;
                count.was_over += many;
            }
            // It may have moved to the records there since.
            let keys = item.keys.into_iter();
            ledger.came.extend(keys.map(|key| (key, id.clone())));
        } else {
            new.push(item);
        }
    }
    if new.is_empty() {
        if is_changed {
            ledger.write(&next)?;
            keep()?;
        }
        return Ok((report, chosen));
    }

    // Before it is opened, which can change how the file is made.
    if !ledger.is_in_the_notes() {
        report.is_copied = back_up(notes, beside)?;
    }
    let mut things = Things::open(notes)?;
    let is_new = things.change(SystemTime::now(), |turn| {
        let mut bring = Bring::new(turn, over.currency, today)?;
        // Or one undo would take all of it back, and the list would still say that it came.
        turn.stays();
        for item in new {
            let wrote = bring.does(turn, &item, &ledger);
            for (what, many) in &item.counts {
                match &wrote {
                    Ok(_) => {
                        let count = report.count(what);
                        count.found += many;
                        count.came += many;
                    }
                    Err(No(why)) => report.not(what, why, *many),
                }
            }
            if let Ok(id) = wrote {
                let id = id.map_or_else(|| NOT_IN_THE_NOTES.into(), |id| id.to_string());
                let keys = item.keys.into_iter();
                ledger.came.extend(keys.map(|key| (key, id.clone())));
            }
        }
        if report.came() > 0 {
            ledger.last = report.clone();
        }
        let is_new = report.came() > 0 || is_changed;
        if is_new {
            // Before the notes are saved: after that, nothing may get in between.
            ledger.write(&next)?;
        }
        Ok::<_, Trouble>(is_new)
    })?;
    if is_new {
        keep()?;
    }
    Ok((report, chosen))
}

/// A window has these games, so what they had saved can be used now. It is only said the first time.
pub fn are_here(notes: &Path, ids: &BTreeSet<String>, report: &mut Report) -> Result<(), Trouble> {
    let beside = notes.parent().ok_or("The notes are in no folder")?;
    let mut copied = ids.iter().filter(|id| games::is_copied(beside, id));
    let Some(first) = copied.next() else {
        return Ok(());
    };
    let mut ledger = settled(beside, notes)?;
    let mut many = 0;
    for id in std::iter::once(first).chain(copied) {
        let key = games::key(id);
        if !ledger.came.contains_key(&key) {
            ledger.waits.remove(&key);
            ledger.came.insert(key, NOT_IN_THE_NOTES.into());
            many += 1;
        }
    }
    if many == 0 {
        return Ok(());
    }
    let count = report.count(games::GAMES);
    count.came += many;
    match count.nots.remove(games::NOT_HERE) {
        Some(waited) if waited > many => {
            count.nots.insert(games::NOT_HERE.into(), waited - many);
        }
        Some(_) => {}
        None => count.found += many,
    }
    ledger.last = report.clone();
    let next = beside.join(NEXT);
    ledger.write(&next)?;
    fs::rename(&next, beside.join(LEDGER)).map_err(|why| cant_write(&why))?;
    Ok(())
}

/// The list as it is. If Bombers stopped halfway last time, the notes say whether that was before
/// or after they were saved.
fn settled(beside: &Path, notes: &Path) -> Result<Ledger, Trouble> {
    let (file, next) = (beside.join(LEDGER), beside.join(NEXT));
    let now = Ledger::read(&file)?.unwrap_or_default();
    if !next.exists() {
        return Ok(now);
    }
    // One that is only half there was never followed by a save.
    let after = Ledger::read(&next).ok().flatten();
    let is_saved = |after: &Ledger| -> Result<bool, Trouble> {
        if !notes.exists() {
            return Ok(false);
        }
        let things = Things::open(notes)?;
        let new = after
            .came
            .iter()
            .filter(|(key, _)| !now.came.contains_key(*key));
        for (_, id) in new {
            if let Ok(id) = id.parse::<Id>()
                && things.look(id)?.is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    };
    match after {
        Some(after) if is_saved(&after)? => {
            fs::rename(&next, &file).map_err(|why| cant_write(&why))?;
            Ok(after)
        }
        _ => {
            fs::remove_file(&next).map_err(|why| cant_write(&why))?;
            Ok(now)
        }
    }
}

/// Whether there was anything to copy.
fn back_up(notes: &Path, beside: &Path) -> Result<bool, Trouble> {
    if !notes.exists() {
        return Ok(false);
    }
    let to = beside.join(BEFORE);
    let part = to.with_extension("part");
    let copy = || -> Result<(), String> {
        if part.exists() {
            fs::remove_file(&part).map_err(|why| why.to_string())?;
        }
        // As a whole, also with what `tatl` wrote just now.
        let say = |why: rusqlite::Error| why.to_string();
        let db =
            Connection::open_with_flags(notes, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(say)?;
        let path = part
            .to_str()
            .ok_or("its folder has a name that can't be written")?;
        db.execute("VACUUM INTO ?1", [path]).map_err(say)?;
        let copy = Connection::open(&part).map_err(say)?;
        let is_whole = copy.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0));
        if is_whole.map_err(say)? != "ok" {
            return Err("the copy isn't whole".into());
        }
        drop(copy);
        fs::rename(&part, &to).map_err(|why| why.to_string())
    };
    copy().map_err(|why| {
        format!("Your notes couldn't be copied first, so nothing came over: {why}")
    })?;
    Ok(true)
}

/// A folder for the copy, which is gone afterwards. Beside the notes, so that one that was left
/// halfway is found and cleared the next time.
struct Work(PathBuf);

const WORK: &str = "from-old-bombers.copy";

impl Work {
    fn new(beside: &Path) -> Result<Self, Trouble> {
        let folder = beside.join(WORK);
        if folder.exists() {
            let _ = fs::remove_dir_all(&folder);
        }
        let made = fs::create_dir_all(&folder);
        made.map_err(|why| format!("There is no room to copy the old records: {why}"))?;
        Ok(Self(folder))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Why something didn't come over. Never in Termina's words, since those have the user's in them.
struct No(&'static str);

impl From<&'static str> for No {
    fn from(why: &'static str) -> Self {
        Self(why)
    }
}

impl From<Trouble> for No {
    fn from(_: Trouble) -> Self {
        Self("it couldn't be kept as it was")
    }
}

impl From<termina_core::Error> for No {
    fn from(why: termina_core::Error) -> Self {
        Trouble::from(why).into()
    }
}

/// What was in Termina before the first came.
struct Bring {
    lock: Lock,
    today: Date,
    there: BTreeSet<(&'static str, String)>,
    /// Amounts of money mean something else in another one.
    is_other_money: bool,
    /// What came now, by all it goes by.
    came: BTreeMap<String, Id>,
}

/// What it is known by, for what there can only be one of.
fn mark(piece: &Piece) -> Option<(&'static str, String)> {
    Some(match piece {
        Piece::Mood(is) => ("mood", handle(&is.name)),
        Piece::FoodKind(is) => ("food", handle(&is.name)),
        Piece::FoodGoal(_) => ("food goal", String::new()),
        Piece::Currency(_) => ("currency", String::new()),
        Piece::Account(is) => ("account", handle(&is.name)),
        Piece::Budget(is) => ("budget", handle(&is.what_for)),
        Piece::Goal(is) => ("goal", handle(&is.name)),
        _ => return None,
    })
}

impl Bring {
    fn new(turn: &Turn, currency: Option<String>, today: Date) -> Result<Self, Trouble> {
        // What is locked is only hidden, and what comes over goes in there too.
        let lock = Lock::default();
        let book = Book {
            things: turn,
            lock: &lock,
            today,
            coin: None,
            units: &Units::default(),
        };
        let digits = book.digits()?;
        let mut there = BTreeSet::new();
        let mut has = |piece: Piece| there.extend(mark(&piece));
        book.all::<Mood>()?
            .into_iter()
            .for_each(|one| has(Piece::Mood(one.is)));
        book.all::<FoodKind>()?
            .into_iter()
            .for_each(|one| has(Piece::FoodKind(one.is)));
        book.all::<FoodGoal>()?
            .into_iter()
            .for_each(|one| has(Piece::FoodGoal(one.is)));
        let accounts = book.all_with::<shared::parts::Account>(digits)?.0;
        accounts
            .into_iter()
            .for_each(|one| has(Piece::Account(one.is)));
        let budgets = book.all_with::<Budget>(digits)?.0;
        budgets
            .into_iter()
            .for_each(|one| has(Piece::Budget(one.is)));
        let goals = book.all_with::<Goal>(digits)?.0;
        goals.into_iter().for_each(|one| has(Piece::Goal(one.is)));
        let here: Option<Kept<Currency>> = book.all()?.pop();
        let is_other_money = match (&here, &currency) {
            (Some(here), Some(old)) => !here.is.code.eq_ignore_ascii_case(old),
            (Some(here), None) => money::digits(Some(&here.is.code)) != money::digits(None),
            (None, _) => false,
        };
        here.into_iter()
            .for_each(|one| has(Piece::Currency(one.is)));
        Ok(Self {
            lock,
            today,
            there,
            is_other_money,
            came: BTreeMap::new(),
        })
    }

    /// The first thing it made in the notes. When any of it goes wrong, none of it is there.
    fn does(&mut self, turn: &mut Turn, item: &Item, ledger: &Ledger) -> Result<Option<Id>, No> {
        let id = match &item.is {
            Is::Pieces(pieces) => self.pieces(turn, pieces)?,
            Is::Habit { habit, aims, more } => self.habit(turn, habit, aims, more)?,
            Is::Tick {
                habit,
                day,
                count,
                is_counted,
            } => {
                let habit = self.id(habit, ledger);
                let habit = habit.ok_or("its habit didn't come over")?;
                self.tick(turn, habit, *day, *count, *is_counted)?
            }
            Is::Page(page) => page_of(turn, page)?,
            Is::Person(person) => people::person_of(turn, person)?,
            Is::Tie(ends) => people::tie(turn, self.both(ends, ledger)?)?,
            Is::TieName(ends, name) => {
                people::name_tie(turn, self.today, name, self.both(ends, ledger)?)?
            }
            Is::Elsewhere => return Ok(None),
        };
        for key in &item.keys {
            self.came.insert(key.clone(), id);
        }
        Ok(Some(id))
    }

    /// Of what came now or another time.
    fn id(&self, key: &str, ledger: &Ledger) -> Option<Id> {
        let before = || ledger.came.get(key)?.parse().ok();
        self.came.get(key).copied().or_else(before)
    }

    fn both(&self, [one, other]: &[String; 2], ledger: &Ledger) -> Result<[Id; 2], No> {
        let ends = self.id(one, ledger).zip(self.id(other, ledger));
        Ok(ends.ok_or("one of them didn't come over")?.into())
    }

    fn pieces(&self, turn: &mut Turn, pieces: &[(Piece, Set)]) -> Result<Id, No> {
        let is_there =
            |(piece, _): &(Piece, Set)| mark(piece).is_some_and(|mark| self.there.contains(&mark));
        if pieces.iter().any(is_there) {
            return Err(THERE.into());
        }
        let is_money = |(piece, _): &(Piece, Set)| piece.section() == MONEY;
        if self.is_other_money && pieces.iter().any(is_money) {
            return Err("your book here is in another currency".into());
        }
        let write = Write {
            lock: &self.lock,
            today: self.today,
            coin: None,
            units: &Units::default(),
            made: Vec::new(),
        };
        let mut made = Vec::new();
        for (piece, more) in pieces {
            match write.brings(turn, piece, more) {
                Ok(id) => made.push(id),
                Err(why) => {
                    for id in made {
                        turn.delete(id)?;
                    }
                    return Err(why.into());
                }
            }
        }
        Ok(*made.first().ok_or("there is nothing in it")?)
    }

    fn habit(
        &self,
        turn: &mut Turn,
        habit: &Habit,
        aims: &[shared::parts::Aim],
        more: &Set,
    ) -> Result<Id, No> {
        let name = habit.name.as_str();
        if turn.section_id(&[habits::PATH, name])?.is_some() {
            return Err(THERE.into());
        }
        let above = turn.section(&[habits::PATH])?;
        let id = turn.new_section(last(Some(above)), name)?;
        let mut inside = || -> Result<(), No> {
            if let Some(look) = habits::look(habit) {
                turn.add(last(Some(id)), &look.said(), None)?;
            }
            for aim in aims {
                let said = habits::aim(aim).said();
                turn.add(last(Some(id)), &said, Some(aim.from))?;
            }
            if !more.is_empty() {
                turn.add(last(Some(id)), &more.clone().said(), None)?;
            }
            Ok(())
        };
        if let Err(why) = inside() {
            turn.delete(id)?;
            return Err(why);
        }
        Ok(id)
    }

    fn tick(
        &self,
        turn: &mut Turn,
        habit: Id,
        day: Date,
        count: f64,
        is_counted: bool,
    ) -> Result<Id, No> {
        if turn.look(habit)?.is_none() {
            return Err("you have thrown that habit away here".into());
        }
        for one in turn.under(Some(habit), false)? {
            if let Found::Piece(said) = &one.is
                && one.date == Some(day)
                && let Some(habits::Is::Tick(_)) = habits::read(&Set::of(said), day, "")
            {
                return Err("that day already says something here".into());
            }
        }
        let said = habits::tick(count, is_counted).said();
        Ok(turn.add(last(Some(habit)), &said, Some(day))?)
    }
}

fn last(above: Option<Id>) -> Spot {
    Spot {
        above,
        order: Order::Last,
    }
}

fn page_of(turn: &mut Turn, page: &pages::Page) -> Result<Id, No> {
    let mut path = page.path.clone();
    // Nothing links to a drawing by its name, so it can have another one.
    let mut n = 2;
    while !page.strokes.is_empty() && turn.section_id(&path)?.is_some() {
        path.clone_from(&page.path);
        if let Some(name) = path.last_mut() {
            *name = format!("{name} {n}");
        }
        n += 1;
    }
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    let (name, above) = path.split_last().ok_or("it has no name")?;
    let there = turn.section_id(&path)?;
    let id = match there {
        // A folder with the same name as a note is one page with it.
        Some(id) => {
            let inside = turn.under(Some(id), false)?;
            if inside
                .iter()
                .any(|one| !matches!(one.is, Found::Section(_)))
            {
                return Err(THERE.into());
            }
            id
        }
        None if above.is_empty() => turn.new_section(last(None), name)?,
        None => {
            let above = turn.section(above)?;
            turn.new_section(last(Some(above)), name)?
        }
    };
    let mut all: Vec<Said> = page.blocks.iter().cloned().map(Said::Text).collect();
    if !page.about.is_empty() {
        all.insert(0, page.about.clone().said());
    }
    let mut made = Vec::new();
    turn.written(page.written);
    let mut write = || -> Result<(), No> {
        for said in &all {
            made.push(turn.add(last(Some(id)), said, None)?);
        }
        let inside = turn.under(Some(id), false)?;
        let inside = inside.iter().filter_map(|one| match &one.is {
            Found::Piece(said) => Some(Set::of(said)),
            _ => None,
        });
        if !inside.eq(all.iter().map(Set::of)) {
            return Err("it came out different".into());
        }
        if !page.strokes.is_empty() {
            draw(turn, id, &[], &page.strokes)?;
        }
        Ok(())
    };
    let wrote = write();
    turn.written(None);
    if let Err(why) = wrote {
        for one in made {
            turn.delete(one)?;
        }
        if there.is_none() {
            turn.delete(id)?;
        }
        return Err(why);
    }
    Ok(id)
}

/// What is said to the user. None when nothing new came.
pub fn told(report: &Report) -> Option<String> {
    let came = report.all.iter().filter(|(_, count)| count.came > 0);
    let mut came: Vec<(u32, &str)> = came
        .map(|(what, count)| (count.came, what.as_str()))
        .collect();
    came.sort_by_key(|(many, _)| std::cmp::Reverse(*many));
    let came: Vec<String> = came
        .iter()
        .map(|(many, what)| format!("{what} ({many})"))
        .collect();
    let kept = match report.is_copied {
        true => format!(
            ". Your notes as they were are in {BEFORE}, beside them. Delete it once all is well"
        ),
        false => String::new(),
    };
    let came = came.join(", ");
    (!came.is_empty()).then(|| format!("Came over from the old Bombers: {came}{kept}"))
}
