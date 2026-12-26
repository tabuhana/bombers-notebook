//! The user's notes, in Termina, and what the parts make of them. On a thread of its own, since
//! reading them can take a moment.

mod book;
mod calendar;
mod fitness;
mod habits;
mod meant;
mod money;
mod moods;
pub mod old;
mod pages;
mod repeat;
mod set;
pub mod times;
mod units;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, SystemTime};

use jiff::Zoned;
use jiff::civil::Date;
use shared::parts::{
    self, Aim, CLOCK, Calendar, Currency, Eaten, Event, Exercise, Felt, Food, FoodKind, Goal,
    Habit, Habits, Kept, Lifted, MOODS, Money, Mood, Moods, OnDay, Other, Paid, Place, Planned,
    Reminder, Todo, Unit, Weight, Workouts,
};
use shared::see::{See, Seen};
use shared::{Home, Lock};
use termina_core::{Is, Things, Undated, Watch};
use tokio::sync::mpsc::UnboundedSender;

use crate::room::News;
use book::{Book, Trouble, Write};
use set::Set;
use units::Units;

/// Where `tatl` keeps its file too.
const FOLDER: &str = "TATL_HOME";
/// How often it looks whether it is another day.
const LOOKS_EVERY: Duration = Duration::from_secs(30);
/// Several changes in a row are read once.
const TOGETHER: Duration = Duration::from_millis(30);

/// Who asked, and with which number.
type Asked = (u64, u64);
type Times = (Vec<Kept<Reminder>>, Vec<Kept<Place>>);

pub enum Word {
    /// The ids of what is new, or why nothing was changed.
    Wrote(Asked, Result<Vec<Option<String>>, String>),
    /// From the Bombers from before, or why that went wrong.
    Came(String),
    /// What the user had chosen there and hasn't here.
    Chose(old::Chosen),
    /// What a game had saved in the Bombers from before.
    OldSaves(Asked, BTreeMap<String, serde_json::Value>),
    /// The clock needs these all the time.
    Times(Vec<Kept<Reminder>>, Vec<Kept<Place>>),
}

enum Order {
    /// All that somebody looks at, in place of before.
    Look(BTreeSet<See>),
    Lock(Lock),
    Write(Asked, Vec<parts::Write>),
    TakeBack(Asked, bool),
    OldSaves(Asked, String),
    /// A window came, and has these.
    Games(BTreeSet<String>),
    /// What Windows counts money in.
    Coin(Option<String>),
    /// What weights are in.
    Unit(Unit),
    Changed,
}

pub struct Notes(Sender<Order>);

impl Notes {
    pub fn new(home: &Home, say: UnboundedSender<News>, lock: Lock) -> Self {
        let (tell, orders) = mpsc::channel();
        let shelf = Shelf {
            file: file(home),
            old: old::folder(home).map(|old| (old, old::Here::of(home))),
            open: None,
            tell: tell.clone(),
            say,
            lock,
            coin: None,
            units: Units::open(&home.folder),
            came: None,
            looked: BTreeSet::new(),
            told: BTreeMap::new(),
            times: None,
            today: today(),
            answers: Vec::new(),
        };
        thread::spawn(move || shelf.stay(&orders));
        Self(tell)
    }

    pub fn look(&self, sees: BTreeSet<See>) {
        let _ = self.0.send(Order::Look(sees));
    }

    pub fn lock(&self, lock: Lock) {
        let _ = self.0.send(Order::Lock(lock));
    }

    pub fn coin(&self, coin: Option<String>) {
        let _ = self.0.send(Order::Coin(coin));
    }

    pub fn unit(&self, unit: Unit) {
        let _ = self.0.send(Order::Unit(unit));
    }

    pub fn write(&self, asked: Asked, all: Vec<parts::Write>) {
        let _ = self.0.send(Order::Write(asked, all));
    }

    pub fn take_back(&self, asked: Asked, again: bool) {
        let _ = self.0.send(Order::TakeBack(asked, again));
    }

    /// Has to be told of every window, since it is when the user hears what came over.
    pub fn games(&self, ids: BTreeSet<String>) {
        let _ = self.0.send(Order::Games(ids));
    }

    /// Asked here, so that the answer waits until everything has come over.
    pub fn old_saves(&self, asked: Asked, game: String) {
        let _ = self.0.send(Order::OldSaves(asked, game));
    }
}

/// A test never sees the user's own notes, unless it says where they are itself.
fn file(home: &Home) -> Option<PathBuf> {
    let folder = match std::env::var_os(FOLDER) {
        Some(folder) => PathBuf::from(folder),
        None if home.is_the_usual() => PathBuf::from(std::env::var_os("APPDATA")?).join("termina"),
        None => home.folder.join("termina"),
    };
    Some(folder.join("termina.db"))
}

fn today() -> Date {
    Zoned::now().date()
}

struct Shelf {
    file: Option<PathBuf>,
    /// Of the Bombers from before.
    old: Option<(PathBuf, old::Here)>,
    open: Option<Open>,
    tell: Sender<Order>,
    say: UnboundedSender<News>,
    lock: Lock,
    coin: Option<String>,
    units: Units,
    /// From the Bombers from before, until there is a window to say it to.
    came: Option<Result<old::Report, String>>,
    looked: BTreeSet<See>,
    /// What each was told last.
    told: BTreeMap<See, Seen>,
    times: Option<Times>,
    today: Date,
    /// Said once everyone has been told what it changed.
    answers: Vec<Word>,
}

struct Open {
    things: Things,
    /// Until it is dropped.
    _watch: Watch,
}

impl Shelf {
    fn stay(mut self, orders: &Receiver<Order>) {
        // Whatever is asked for meanwhile waits until this is done.
        self.bring();
        // There may be reminders in it, that ring with the window closed.
        if self.file.as_deref().is_some_and(Path::exists) {
            let _ = self.open();
        }
        self.tell_times();
        loop {
            let mut is_new = false;
            match orders.recv_timeout(LOOKS_EVERY) {
                Ok(order) => is_new |= self.hear(order),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            while let Ok(order) = orders.recv_timeout(TOGETHER) {
                is_new |= self.hear(order);
            }
            let today = today();
            if today != self.today {
                self.today = today;
                is_new = true;
            }
            if is_new {
                self.tell_all();
            }
            for answer in std::mem::take(&mut self.answers) {
                let _ = self.say.send(News::Notes(answer));
            }
        }
    }

    fn bring(&mut self) {
        let (Some((old, here)), Some(file)) = (&self.old, &self.file) else {
            return;
        };
        let came = old::bring(old, file, here, self.today).map(|(report, chosen)| {
            let _ = self.say.send(News::Notes(Word::Chose(chosen)));
            report
        });
        self.came = Some(came.map_err(|why| why.0));
    }

    fn has_games(&mut self, ids: &BTreeSet<String>) {
        let said = match self
            .came
            .take()
            .unwrap_or_else(|| Ok(old::Report::default()))
        {
            Ok(mut report) => {
                // When this fails they are still copied, and the next window tries again.
                if let Some(file) = &self.file {
                    let _ = old::are_here(file, ids, &mut report);
                }
                old::told(&report)
            }
            // What stands before the first colon is shown as its heading.
            Err(why) => Some(format!("Nothing came over from the old Bombers: {why}")),
        };
        if let Some(said) = said {
            let _ = self.say.send(News::Notes(Word::Came(said)));
        }
    }

    /// Whether anything has to be read again.
    fn hear(&mut self, order: Order) -> bool {
        match order {
            Order::Look(sees) => {
                self.told.retain(|see, _| sees.contains(see));
                self.looked = sees;
            }
            Order::Lock(lock) => self.lock = lock,
            Order::Coin(coin) => self.coin = coin,
            Order::Unit(unit) => self.units.becomes(unit, SystemTime::now()),
            Order::Changed => {}
            Order::Write(asked, all) => {
                let wrote = self.write(&all).map_err(|why| why.0);
                self.answers.push(Word::Wrote(asked, wrote));
            }
            Order::TakeBack(asked, again) => {
                let took = self.take_back(again).map(|()| Vec::new());
                let took = took.map_err(|why| why.0);
                self.answers.push(Word::Wrote(asked, took));
            }
            Order::Games(ids) => {
                self.has_games(&ids);
                return false;
            }
            Order::OldSaves(asked, game) => {
                let beside = self.file.as_deref().and_then(Path::parent);
                let saves = beside.map(|beside| old::saves(beside, &game));
                self.answers
                    .push(Word::OldSaves(asked, saves.unwrap_or_default()));
                return false;
            }
        }
        true
    }

    fn open(&mut self) -> Result<&mut Things, Trouble> {
        if self.open.is_none() {
            let file = self
                .file
                .as_ref()
                .ok_or("This PC has no folder for the notes")?;
            if let Some(folder) = file.parent() {
                let made = std::fs::create_dir_all(folder);
                made.map_err(|why| format!("The folder for the notes couldn't be made: {why}"))?;
            }
            let things = Things::open(file)?;
            let tell = self.tell.clone();
            let changed = move |_| drop(tell.send(Order::Changed));
            let watch = termina_core::watch(file, things.last_change()?, changed)?;
            self.open = Some(Open {
                things,
                _watch: watch,
            });
        }
        let open = self.open.as_mut().ok_or("The notes aren't open")?;
        Ok(&mut open.things)
    }

    fn write(&mut self, all: &[parts::Write]) -> Result<Vec<Option<String>>, Trouble> {
        let (lock, today, coin) = (self.lock.clone(), today(), self.coin.clone());
        self.open()?;
        let open = self.open.as_mut().ok_or("The notes aren't open")?;
        let units = &self.units;
        open.things.change(SystemTime::now(), |turn| {
            let mut write = Write {
                lock: &lock,
                today,
                coin: coin.as_deref(),
                units,
                made: Vec::new(),
            };
            for one in all {
                let made = write.does(turn, one)?;
                write.made.push(made);
            }
            let made = write.made.into_iter();
            Ok(made.map(|id| id.map(|id| id.to_string())).collect())
        })
    }

    fn take_back(&mut self, again: bool) -> Result<(), Trouble> {
        // Nobody can tell yet what it was about.
        let parts = [
            parts::NOTEBOOK,
            parts::CALENDAR,
            parts::FITNESS,
            parts::HABITS,
        ];
        let parts = parts.into_iter().chain([MOODS, parts::MONEY, CLOCK]);
        if parts.into_iter().any(|part| !self.lock.shows(part)) {
            return Err("Open what is locked first. It could be something in there".into());
        }
        let (things, now) = (self.open()?, SystemTime::now());
        let (step, none) = if again {
            (things.redo(now)?, "There is nothing to do again")
        } else {
            (things.undo(now)?, "There is nothing to take back")
        };
        step.map(drop).ok_or_else(|| none.into())
    }

    fn tell_all(&mut self) {
        for see in self.looked.clone() {
            let seen = self.see(&see).unwrap_or_else(|why| Seen::Trouble(why.0));
            if self.told.get(&see) != Some(&seen) {
                self.told.insert(see.clone(), seen.clone());
                let _ = self.say.send(News::Seen(see, Box::new(seen)));
            }
        }
        self.tell_times();
    }

    // Also what is locked: a reminder rings, and only doesn't say what for.
    fn tell_times(&mut self) {
        let times = match &self.open {
            Some(open) => {
                let book = Book {
                    things: &open.things,
                    lock: &self.lock,
                    today: self.today,
                    coin: self.coin.as_deref(),
                    units: &self.units,
                };
                let Ok(times) = book.all().and_then(|one| Ok((one, book.all()?))) else {
                    return;
                };
                times
            }
            None => (Vec::new(), Vec::new()),
        };
        if self.times.as_ref() != Some(&times) {
            self.times = Some(times.clone());
            let _ = self.say.send(News::Notes(Word::Times(times.0, times.1)));
        }
    }

    fn see(&mut self, see: &See) -> Result<Seen, Trouble> {
        self.open()?;
        let open = self.open.as_ref().ok_or("The notes aren't open")?;
        let book = Book {
            things: &open.things,
            lock: &self.lock,
            today: self.today,
            coin: self.coin.as_deref(),
            units: &self.units,
        };
        Ok(match see {
            See::Calendar { from, to } => Seen::Calendar(calendar_of(&book, &(*from..=*to))?),
            See::Food { from, to } => Seen::Food(food_of(&book, *from..=*to)?),
            See::Workouts { from, to } => Seen::Workouts(workouts_of(&book, &(*from..=*to))?),
            See::Habits { from, to } => Seen::Habits(habits_of(&book, &(*from..=*to))?),
            See::Moods { from, to } => Seen::Moods(moods_of(&book, *from..=*to)?),
            See::Money { from, to } => Seen::Money(money_of(&book, &(*from..=*to))?),
            See::Pages => Seen::Pages(pages::pages(&book)?),
            See::Page { id } => Seen::Page(pages::page(&book, id)?),
            See::Found { words } => Seen::Found(pages::found(&book, words)?),
            See::Meant { line } => {
                let known = meant::Known::of(&book)?;
                Seen::Meant(meant::meant(line, &known, Zoned::now().datetime()))
            }
            See::Clock
            | See::Played
            | See::Fetched { .. }
            | See::Weather
            | See::WeatherMap
            | See::Towns { .. }
            | See::Music
            | See::Songs
            | See::Stations
            | See::Spectrum
            | See::Monitor => return Err("The notes know nothing of that".into()),
        })
    }
}

fn calendar_of(book: &Book, days: &RangeInclusive<Date>) -> Result<Calendar, Trouble> {
    let mut events: Vec<OnDay<Event>> = Vec::new();
    // Without a day it is only a note, and it is in the notebook.
    for path in [&["calendar", "events"], &["calendar", "repeating"]] {
        let all = book.all_in::<Event>(path, 2)?.0;
        events.extend(
            all.iter()
                .flat_map(|one| calendar::on(&one.id, &one.is, days)),
        );
    }
    events.sort_by(|a, b| (a.day, a.is.time, &a.is.name).cmp(&(b.day, b.is.time, &b.is.name)));
    let mut todos: Vec<Kept<Todo>> = book.all()?;
    todos.retain(|todo| calendar::is_shown(&todo.is, days));
    Ok(Calendar {
        events,
        todos,
        others: others(book, days)?,
    })
}

/// What the other parts have on these days, so that a day shows all there was.
fn others(book: &Book, days: &RangeInclusive<Date>) -> Result<Vec<Other>, Trouble> {
    let mut others = Vec::new();
    let other = |day, section: &str, name: String| Other {
        day,
        time: None,
        section: section.into(),
        name,
        colour: None,
    };
    if book.lock.shows(parts::FITNESS) {
        for Kept { is, .. } in book.between::<Planned>(days.clone(), 2)?.0 {
            others.push(other(is.day, parts::FITNESS, is.what));
        }
        let mut lifted: BTreeSet<(Date, String)> = BTreeSet::new();
        for Kept { is, .. } in book.between::<Lifted>(days.clone(), 2)?.0 {
            // Each exercise once, however many sets it had.
            if lifted.insert((is.day, termina_core::handle(&is.name))) {
                others.push(other(is.day, parts::FITNESS, is.name));
            }
        }
    }
    if book.lock.shows(parts::HABITS) {
        for habit in habits_of(book, days)?.habits {
            let Habit { name, colour, .. } = habit.habit.is;
            let met = habit.days.into_iter().filter(|day| day.is_met);
            others.extend(met.map(|day| Other {
                colour,
                ..other(day.day, parts::HABITS, name.clone())
            }));
        }
    }
    if book.lock.shows(MOODS) {
        let Moods { moods, felt, .. } = moods_of(book, days.clone())?;
        for Kept { is, .. } in felt {
            for name in is.moods {
                let mood = moods.iter().find(|mood| set::is_same(&mood.is.name, &name));
                others.push(Other {
                    time: is.time,
                    colour: mood.map(|mood| mood.is.colour),
                    ..other(is.day, MOODS, name)
                });
            }
        }
    }
    if book.lock.shows(parts::MONEY) {
        let digits = book.digits()?;
        for Kept { is, .. } in book.all_with::<parts::Bill>(digits)?.0 {
            let all = repeat::days(is.next, Some(is.every), days).into_iter();
            others.extend(all.map(|day| other(day, parts::MONEY, is.name.clone())));
        }
    }
    if book.lock.shows(CLOCK) {
        for Kept { is, .. } in book.all::<Reminder>()? {
            let all = repeat::days(is.day, is.every, days).into_iter();
            others.extend(all.map(|day| Other {
                time: Some(is.time),
                ..other(day, CLOCK, is.name.clone())
            }));
        }
    }
    others.sort_by_key(|other| (other.day, other.time));
    Ok(others)
}

fn food_of(book: &Book, days: RangeInclusive<Date>) -> Result<Food, Trouble> {
    let eaten = book.between::<Eaten>(days.clone(), 2)?.0;
    Ok(Food {
        kinds: book.all::<FoodKind>()?,
        planned: book.between(days, 2)?.0,
        goal: book.all()?.pop(),
        days: fitness::added_up(&eaten),
        eaten,
    })
}

fn workouts_of(book: &Book, days: &RangeInclusive<Date>) -> Result<Workouts, Trouble> {
    let mut lifted = book.between::<Lifted>(book.ever(), 2)?.0;
    let best = fitness::best(&lifted);
    lifted.retain(|one| days.contains(&one.is.day));
    Ok(Workouts {
        plan: book.all::<Exercise>()?,
        weights: book.between::<Weight>(days.clone(), 2)?.0,
        lifted,
        best,
    })
}

fn habits_of(book: &Book, days: &RangeInclusive<Date>) -> Result<Habits, Trouble> {
    let mut all = Vec::new();
    let Some(section) = book.things.section_id(&[habits::PATH])? else {
        return Ok(Habits::default());
    };
    let written = |at| book.day_of(at);
    for one in book.things.under(Some(section), false)? {
        let Is::Section(name) = one.is else {
            continue;
        };
        let id = one.id.to_string();
        let mut habit = Habit {
            name,
            colour: None,
            unit: None,
        };
        let (mut aims, mut ticks): (Vec<Kept<Aim>>, _) = (Vec::new(), Vec::new());
        let ever = Undated::DayWritten(&written);
        for piece in book.things.between(Some(one.id), book.ever(), ever)? {
            let Is::Piece(said) = &piece.is else {
                continue;
            };
            match habits::read(&Set::of(said), piece.day, &id) {
                Some(habits::Is::Look { colour, unit }) => {
                    (habit.colour, habit.unit) = (colour, unit);
                }
                Some(habits::Is::Aim(is)) => aims.push(Kept {
                    id: piece.id.to_string(),
                    is,
                }),
                Some(habits::Is::Tick(count)) => ticks.push((piece.day, count)),
                None => {}
            }
        }
        let habit = Kept { id, is: habit };
        all.push(habits::days(habit, aims, &ticks, days, book.today));
    }
    Ok(Habits {
        total: habits::total(&all),
        habits: all,
    })
}

fn moods_of(book: &Book, days: RangeInclusive<Date>) -> Result<Moods, Trouble> {
    let mut moods = book.all::<Mood>()?;
    if moods.is_empty() {
        moods = moods::first();
    }
    let mut felt = book.between::<Felt>(book.ever(), 2)?.0;
    let most = moods::most(&moods, &felt);
    felt.retain(|felt| days.contains(&felt.is.day));
    felt.sort_by_key(|felt| (felt.is.day, felt.is.time));
    Ok(Moods { moods, felt, most })
}

fn money_of(book: &Book, days: &RangeInclusive<Date>) -> Result<Money, Trouble> {
    let digits = book.digits()?;
    let mut unread = 0;
    let mut count = |more: u32| unread += more;
    // A balance is all there ever was.
    let (mut paid, more) = book.between::<Paid>(book.ever(), digits)?;
    count(more);
    let (accounts, more) = book.all_with(digits)?;
    count(more);
    let (budgets, more) = book.all_with(digits)?;
    count(more);
    let (goals, more) = book.all_with::<Goal>(digits)?;
    count(more);
    let (bills, more) = book.all_with(digits)?;
    count(more);
    let accounts = money::balances(accounts, &paid);
    let (budgets, left) = money::budgets(budgets, &paid, book.today);
    paid.retain(|one| days.contains(&one.is.day));
    let currency: Option<Kept<Currency>> = book.all()?.pop();
    let picked = currency.as_ref().map(|one| one.is.code.as_str());
    let coin = picked.or(book.follows()?);
    Ok(Money {
        coin: coin.map(Into::into),
        currency,
        digits,
        accounts,
        paid,
        budgets,
        goals,
        bills,
        left,
        unread,
    })
}
