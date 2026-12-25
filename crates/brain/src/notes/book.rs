//! The user's notes, for the parts: what may be read, and how something is changed.

use std::ops::RangeInclusive;
use std::time::SystemTime;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use shared::Lock;
use shared::parts::{
    self, Account, Aim, Bill, Budget, CALENDAR, CLOCK, Currency, Exercise, FITNESS, Felt, FoodGoal,
    HABITS, Habit, Kept, Lifted, MONEY, MOODS, Mood, NOTEBOOK, Paid, Piece, Place, Unit,
};
use termina_core::{Found, Id, Is, Order, Spot, Things, Turn, Undated};

use super::set::{Keeps, Of, Set, is_same};
use super::units::Units;
use super::{fitness, habits, money, moods, pages, repeat, times};

pub const GONE: &str = "That isn't there any more";
const LOCKED: &str = "That is locked";

/// In plain words.
#[derive(Debug)]
pub struct Trouble(pub String);

impl From<termina_core::Error> for Trouble {
    fn from(why: termina_core::Error) -> Self {
        Self(why.to_string())
    }
}

impl From<&str> for Trouble {
    fn from(why: &str) -> Self {
        Self(why.into())
    }
}

impl From<String> for Trouble {
    fn from(why: String) -> Self {
        Self(why)
    }
}

/// Where the parts keep their things.
const PARTS: &[(&str, &str)] = &[
    ("calendar", CALENDAR),
    ("food", FITNESS),
    ("workout", FITNESS),
    ("weight", FITNESS),
    ("habits", HABITS),
    ("moods", MOODS),
    ("money", MONEY),
    ("clock", CLOCK),
];

pub fn part_of(path: &[String]) -> Option<&'static str> {
    let first = path.first()?;
    let mut parts = PARTS.iter();
    parts
        .find(|(name, _)| is_same(name, first))
        .map(|(_, part)| *part)
}

/// To read in.
pub struct Book<'a> {
    pub things: &'a Things,
    pub lock: &'a Lock,
    pub today: Date,
    /// What Windows counts money in.
    pub coin: Option<&'a str>,
    pub units: &'a Units,
}

impl Book<'_> {
    pub fn day_of(&self, at: SystemTime) -> Date {
        let at = Timestamp::try_from(at).unwrap_or(Timestamp::UNIX_EPOCH);
        TimeZone::system().to_datetime(at).date()
    }

    pub fn ever(&self) -> RangeInclusive<Date> {
        Date::MIN..=Date::MAX
    }

    /// Whether what is there may be shown.
    pub fn shows(&self, path: &[String]) -> bool {
        self.lock.shows(part_of(path).unwrap_or(NOTEBOOK))
    }

    /// It can be in several places, and one that is locked is enough.
    pub fn may(&self, id: Id) -> Result<(), Trouble> {
        let found = self.things.look(id)?.ok_or(GONE)?;
        let places = self.things.places(id)?;
        let is_shown = places.into_iter().all(|mut place| {
            if let Is::Section(name) = &found.is {
                place.push(name.clone());
            }
            self.shows(&place)
        });
        if is_shown { Ok(()) } else { Err(LOCKED.into()) }
    }

    pub fn digits(&self) -> Result<u8, Trouble> {
        // The digits are what this is about, so they can't be needed for it.
        let currency = self.all_with::<Currency>(2)?.0;
        let code = currency.first().map(|currency| currency.is.code.as_str());
        Ok(money::digits(code.or(self.follows()?)))
    }

    /// What Windows has, for a book that doesn't say. Amounts that are there without one were
    /// written with two digits, and never become something else.
    pub fn follows(&self) -> Result<Option<&str>, Trouble> {
        let coin = self.coin.filter(|coin| money::is_currency(coin));
        let is_new = self.things.section_id(Currency::PATH)?.is_none();
        Ok(coin.filter(|coin| is_new || money::digits(Some(coin)) == money::digits(None)))
    }

    /// All there are, in their order, for a list that has no days.
    pub fn all<T: Keeps>(&self) -> Result<Vec<Kept<T>>, Trouble> {
        Ok(self.all_with(2)?.0)
    }

    /// With how many couldn't be read.
    pub fn all_with<T: Keeps>(&self, digits: u8) -> Result<(Vec<Kept<T>>, u32), Trouble> {
        self.all_in(T::PATH, digits)
    }

    pub fn all_in<T: Keeps>(
        &self,
        path: &[&str],
        digits: u8,
    ) -> Result<(Vec<Kept<T>>, u32), Trouble> {
        let Some(section) = self.things.section_id(path)? else {
            return Ok((Vec::new(), 0));
        };
        let at: Vec<String> = path.iter().map(|name| (*name).into()).collect();
        let (mut all, mut unread) = (Vec::new(), 0);
        for Found { id, date, is, .. } in self.things.under(Some(section), false)? {
            let Is::Piece(said) = is else {
                continue;
            };
            let of = Of {
                set: &Set::of(&said),
                day: date,
                at: &at,
                digits,
                unit: self.units.at(id.datetime()),
            };
            match T::read(&of) {
                Some(is) => all.push(Kept {
                    id: id.to_string(),
                    is,
                }),
                None => unread += 1,
            }
        }
        Ok((all, unread))
    }

    /// The ones of these days, oldest first. What was typed without a day is of the day it was
    /// written.
    pub fn between<T: Keeps>(
        &self,
        days: RangeInclusive<Date>,
        digits: u8,
    ) -> Result<(Vec<Kept<T>>, u32), Trouble> {
        let Some(section) = self.things.section_id(T::PATH)? else {
            return Ok((Vec::new(), 0));
        };
        if days.is_empty() {
            return Ok((Vec::new(), 0));
        }
        let written = |at| self.day_of(at);
        let found = self
            .things
            .between(Some(section), days, Undated::DayWritten(&written))?;
        let (mut all, mut unread) = (Vec::new(), 0);
        for one in found {
            let Is::Piece(said) = &one.is else {
                continue;
            };
            let Some(place) = one.places.iter().find(|place| T::is_at(place)) else {
                continue;
            };
            let of = Of {
                set: &Set::of(said),
                day: Some(one.day),
                at: place,
                digits,
                unit: self.units.at(one.id.datetime()),
            };
            match T::read(&of) {
                Some(is) => all.push(Kept {
                    id: one.id.to_string(),
                    is,
                }),
                None => unread += 1,
            }
        }
        Ok((all, unread))
    }
}

/// Everything that was asked for at once.
pub struct Write<'a> {
    pub lock: &'a Lock,
    pub today: Date,
    pub coin: Option<&'a str>,
    pub units: &'a Units,
    /// What each change before this one made.
    pub made: Vec<Option<Id>>,
}

/// Does the same with whichever piece it is.
macro_rules! each {
    ($piece:expr, $one:ident => $does:expr) => {
        match $piece {
            Piece::Event($one) => $does,
            Piece::Todo($one) => $does,
            Piece::FoodKind($one) => $does,
            Piece::Eaten($one) => $does,
            Piece::Planned($one) => $does,
            Piece::FoodGoal($one) => $does,
            Piece::Exercise($one) => $does,
            Piece::Lifted($one) => $does,
            Piece::Weight($one) => $does,
            Piece::Mood($one) => $does,
            Piece::Felt($one) => $does,
            Piece::Currency($one) => $does,
            Piece::Account($one) => $does,
            Piece::Paid($one) => $does,
            Piece::Budget($one) => $does,
            Piece::Goal($one) => $does,
            Piece::Bill($one) => $does,
            Piece::Reminder($one) => $does,
            Piece::Place($one) => $does,
            Piece::Habit(_) | Piece::Aim(_) => Err(Trouble::from("That goes another way")),
        }
    };
}

impl Write<'_> {
    pub fn book<'a>(&'a self, turn: &'a Turn) -> Book<'a> {
        Book {
            things: turn,
            lock: self.lock,
            today: self.today,
            coin: self.coin,
            units: self.units,
        }
    }

    pub fn may(&self, turn: &Turn, id: Id) -> Result<(), Trouble> {
        self.book(turn).may(id)
    }

    /// `#0` is what the first change made.
    pub fn id(&self, turn: &Turn, said: &str) -> Result<Id, Trouble> {
        let id = match said.strip_prefix('#') {
            Some(n) => {
                let n: usize = n.parse().map_err(|_| GONE)?;
                self.made.get(n).copied().flatten()
            }
            None if moods::came(said) => {
                let came = moods::first().into_iter().find(|mood| mood.id == said);
                let came = came.ok_or(GONE)?.is.name;
                let mut there = self.book(turn).all::<Mood>()?.into_iter();
                let same = there.find(|mood| is_same(&mood.is.name, &came));
                same.and_then(|mood| mood.id.parse().ok())
            }
            None => said.parse().ok(),
        };
        Ok(id.ok_or(GONE)?)
    }

    pub fn does(&mut self, turn: &mut Turn, write: &parts::Write) -> Result<Option<Id>, Trouble> {
        match write {
            parts::Write::New(piece) => self.adds(turn, piece).map(Some),
            parts::Write::Change { id, to } => {
                if matches!(to, Piece::Mood(_)) {
                    keep_first_moods(turn, &self.book(turn).all::<Mood>()?)?;
                }
                let id = self.id(turn, id)?;
                self.may(turn, id)?;
                self.changes(turn, id, to)?;
                Ok(None)
            }
            parts::Write::Remove { id } => {
                if moods::came(id) {
                    keep_first_moods(turn, &self.book(turn).all::<Mood>()?)?;
                }
                let id = self.id(turn, id)?;
                self.may(turn, id)?;
                turn.delete(id)?;
                Ok(None)
            }
            parts::Write::Tick { habit, day, count } => {
                self.tick(turn, habit, *day, *count)?;
                Ok(None)
            }
            parts::Write::PayBill { bill, day } => self.pay(turn, bill, *day).map(Some),
            parts::Write::Note(note) => pages::change(self, turn, note),
        }
    }

    fn adds(&self, turn: &mut Turn, piece: &Piece) -> Result<Id, Trouble> {
        is_right(piece)?;
        match piece {
            Piece::Habit(habit) => {
                let above = turn.section(&[habits::PATH])?;
                let id = turn.new_section(last(above), habit.name.trim())?;
                if let Some(look) = habits::look(habit) {
                    turn.add(last(id), &look.said(), None)?;
                }
                return Ok(id);
            }
            Piece::Aim(aim) => {
                let habit = self.habit(turn, &aim.habit)?;
                return Ok(turn.add(last(habit), &habits::aim(aim).said(), Some(aim.from))?);
            }
            Piece::Mood(_) => keep_first_moods(turn, &self.book(turn).all::<Mood>()?)?,
            // There is only one of each.
            Piece::Currency(new) => {
                self.can_be_in(turn, new)?;
                remove_all::<Currency>(turn, &self.book(turn).all()?)?;
            }
            Piece::FoodGoal(_) => remove_all::<FoodGoal>(turn, &self.book(turn).all()?)?,
            Piece::Account(_)
            | Piece::Paid(_)
            | Piece::Budget(_)
            | Piece::Goal(_)
            | Piece::Bill(_) => self.keep_currency(turn)?,
            _ => {}
        }
        let digits = self.book(turn).digits()?;
        each!(piece, one => add(turn, one, digits))
    }

    // Amounts are kept as they are read, so with fewer digits some would be lost.
    fn can_be_in(&self, turn: &Turn, new: &Currency) -> Result<(), Trouble> {
        let book = self.book(turn);
        let digits = book.digits()?;
        if money::digits(Some(&new.code.to_uppercase())) < digits
            && !book.between::<Paid>(book.ever(), digits)?.0.is_empty()
        {
            return Err("That currency has fewer digits than what is in the book".into());
        }
        Ok(())
    }

    /// With the first amount, so that it means the same on another PC.
    fn keep_currency(&self, turn: &mut Turn) -> Result<(), Trouble> {
        let book = self.book(turn);
        if !book.all::<Currency>()?.is_empty() {
            return Ok(());
        }
        let Some(code) = book.follows()?.map(Into::into) else {
            return Ok(());
        };
        add(turn, &Currency { code }, 2).map(drop)
    }

    /// As it was somewhere else, with the names that have no place in the part. It is read again
    /// right away, and isn't there when it came out different.
    pub fn brings(&self, turn: &mut Turn, piece: &Piece, more: &Set) -> Result<Id, Trouble> {
        is_right(piece)?;
        let digits = self.book(turn).digits()?;
        each!(piece, one => bring(turn, one, more, digits))
    }

    fn changes(&self, turn: &mut Turn, id: Id, to: &Piece) -> Result<(), Trouble> {
        is_right(to)?;
        let digits = self.book(turn).digits()?;
        match to {
            Piece::Habit(habit) => return change_habit(turn, id, habit),
            Piece::Aim(aim) => {
                turn.say(id, &habits::aim(aim).said())?;
                return Ok(turn.set_date(id, Some(aim.from))?);
            }
            Piece::Account(to) => {
                let before: Account = read_one(turn, id, digits)?;
                let is = |name: &str| is_same(name, &before.name);
                rename_in::<Paid>(turn, digits, |paid| {
                    let to_it = paid.to.as_deref().is_some_and(is);
                    if to_it {
                        paid.to = Some(to.name.clone());
                    }
                    let of_it = is(&paid.account);
                    if of_it {
                        paid.account.clone_from(&to.name);
                    }
                    to_it || of_it
                })?;
                rename_in::<Bill>(turn, digits, |bill| {
                    let of_it = is(&bill.account);
                    if of_it {
                        bill.account.clone_from(&to.name);
                    }
                    of_it
                })?;
            }
            Piece::Budget(to) => {
                let before: Budget = read_one(turn, id, digits)?;
                let renames = |what_for: &mut Option<String>| {
                    let is = what_for
                        .as_ref()
                        .is_some_and(|one| is_same(one, &before.what_for));
                    if is {
                        *what_for = Some(to.what_for.clone());
                    }
                    is
                };
                rename_in::<Paid>(turn, digits, |paid| renames(&mut paid.what_for))?;
                rename_in::<Bill>(turn, digits, |bill| renames(&mut bill.what_for))?;
            }
            Piece::Mood(to) => {
                let before: Mood = read_one(turn, id, digits)?;
                rename_in::<Felt>(turn, digits, |felt| {
                    let mut is_in = false;
                    for mood in &mut felt.moods {
                        if is_same(mood, &before.name) {
                            mood.clone_from(&to.name);
                            is_in = true;
                        }
                    }
                    is_in
                })?;
            }
            Piece::Currency(new) => self.can_be_in(turn, new)?,
            _ => {}
        }
        each!(to, one => change(turn, id, one, digits))
    }

    fn habit(&self, turn: &Turn, said: &str) -> Result<Id, Trouble> {
        let id = self.id(turn, said)?;
        self.may(turn, id)?;
        let places = turn.places(id)?;
        let is_one = places
            .iter()
            .any(|place| super::set::is_path(place, &[habits::PATH]));
        match turn.look(id)?.map(|found| found.is) {
            Some(Is::Section(_)) if is_one => Ok(id),
            _ => Err("That isn't a habit".into()),
        }
    }

    fn tick(
        &self,
        turn: &mut Turn,
        habit: &str,
        day: Date,
        count: Option<f64>,
    ) -> Result<(), Trouble> {
        if day > self.today {
            return Err("That day hasn't come yet".into());
        }
        if count.is_some_and(|count| !count.is_finite() || count < 0.0) {
            return Err("That isn't how often something can be done".into());
        }
        let habit = self.habit(turn, habit)?;
        let book = self.book(turn);
        let written = |at| book.day_of(at);
        let all = book
            .things
            .between(Some(habit), book.ever(), Undated::DayWritten(&written))?;
        let (mut is_counted, mut before) = (false, Vec::new());
        for one in all {
            let Is::Piece(said) = &one.is else {
                continue;
            };
            match habits::read(&Set::of(said), one.day, "") {
                Some(habits::Is::Tick(_)) if one.day == day => before.push(one.id),
                Some(habits::Is::Aim(_)) => is_counted = true,
                Some(habits::Is::Look { unit: Some(_), .. }) => is_counted = true,
                _ => {}
            }
        }
        let said = count.map(|count| habits::tick(count, is_counted).said());
        // The one there is changes, so that the day's history is in one place.
        match (said, before.split_first()) {
            (Some(said), Some((first, rest))) => {
                turn.say(*first, &said)?;
                turn.set_date(*first, Some(day))?;
                before = rest.to_vec();
            }
            (Some(said), None) => drop(turn.add(last(habit), &said, Some(day))?),
            (None, _) => {}
        }
        for id in before {
            turn.delete(id)?;
        }
        Ok(())
    }

    fn pay(&self, turn: &mut Turn, bill: &str, day: Date) -> Result<Id, Trouble> {
        let id = self.id(turn, bill)?;
        self.may(turn, id)?;
        let digits = self.book(turn).digits()?;
        let mut bill: Bill = read_one(turn, id, digits)?;
        let before = set_of(turn, id)?;
        let paid = Paid {
            day,
            account: bill.account.clone(),
            amount: bill.amount,
            what_for: bill.what_for.clone(),
            note: Some(bill.name.clone()),
            to: None,
        };
        let began = before.read(money::ANCHOR).unwrap_or(bill.next);
        let next = repeat::after(began, bill.every, bill.next);
        bill.next = next.ok_or("There is no next day for it")?;
        let set = bill.write(digits).0.put(money::ANCHOR, began);
        turn.say(id, &set.with_rest(&before, Bill::NAMES).said())?;
        turn.set_date(id, Some(bill.next))?;
        add(turn, &paid, digits)
    }
}

fn last(above: Id) -> Spot {
    Spot {
        above: Some(above),
        order: Order::Last,
    }
}

fn add<T: Keeps>(turn: &mut Turn, one: &T, digits: u8) -> Result<Id, Trouble> {
    let path = one.path();
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    let above = turn.section(&path)?;
    let (set, day) = one.write(digits);
    Ok(turn.add(last(above), &set.said(), day)?)
}

fn bring<T: Keeps + PartialEq>(
    turn: &mut Turn,
    one: &T,
    more: &Set,
    digits: u8,
) -> Result<Id, Trouble> {
    let path = one.path();
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    let above = turn.section(&path)?;
    let (mut set, day) = one.write(digits);
    if let Some(began) = more
        .one(money::ANCHOR)
        .filter(|_| T::NAMES.contains(&money::ANCHOR))
    {
        set = set.put(money::ANCHOR, began);
    }
    let id = turn.add(last(above), &set.with_rest(more, T::NAMES).said(), day)?;
    if read_one::<T>(turn, id, digits).is_ok_and(|read| read == *one) {
        return Ok(id);
    }
    turn.delete(id)?;
    Err("It came out different".into())
}

fn set_of(turn: &Turn, id: Id) -> Result<Set, Trouble> {
    match turn.look(id)?.map(|found| found.is) {
        Some(Is::Piece(said)) => Ok(Set::of(&said)),
        _ => Err(GONE.into()),
    }
}

fn read_one<T: Keeps>(turn: &Turn, id: Id, digits: u8) -> Result<T, Trouble> {
    let set = set_of(turn, id)?;
    let places = turn.places(id)?;
    let place = places.iter().find(|place| T::is_at(place)).ok_or(GONE)?;
    let day = turn.look(id)?.and_then(|found| found.date);
    let of = Of {
        set: &set,
        day,
        at: place,
        digits,
        // What Bombers wrote itself says it.
        unit: Unit::Kg,
    };
    Ok(T::read(&of).ok_or(GONE)?)
}

fn change<T: Keeps>(turn: &mut Turn, id: Id, to: &T, digits: u8) -> Result<(), Trouble> {
    let before = set_of(turn, id)?;
    let places = turn.places(id)?;
    let place = places
        .iter()
        .find(|place| T::is_at(place))
        .ok_or(GONE)?
        .clone();
    let day_before = turn.look(id)?.and_then(|found| found.date);
    let (mut set, day) = to.write(digits);
    // A bill that is still for the same day keeps the day it began on.
    if day == day_before
        && T::NAMES.contains(&money::ANCHOR)
        && set.one(money::ANCHOR).is_some()
        && let Some(began) = before.one(money::ANCHOR)
    {
        set = set.put(money::ANCHOR, began);
    }
    turn.say(id, &set.with_rest(&before, T::NAMES).said())?;
    turn.set_date(id, day)?;
    let path = to.path();
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    if !super::set::is_path(&place, &path) {
        let from: Vec<&str> = place.iter().map(String::as_str).collect();
        let from = turn.section_id(&from)?;
        let above = turn.section(&path)?;
        turn.place(id, from, last(above))?;
    }
    Ok(())
}

fn change_habit(turn: &mut Turn, id: Id, to: &Habit) -> Result<(), Trouble> {
    let Some(Is::Section(name)) = turn.look(id)?.map(|found| found.is) else {
        return Err(GONE.into());
    };
    let to_name = to.name.trim();
    let id = if name == to_name {
        id
    } else {
        turn.rename(id, to_name)?
    };
    let looks = turn
        .under(Some(id), false)?
        .into_iter()
        .filter_map(|one| match &one.is {
            Is::Piece(said) => Set::of(said).has_only(habits::NAMES).then_some(one.id),
            _ => None,
        });
    let mut looks = looks.collect::<Vec<_>>().into_iter();
    match (habits::look(to), looks.next()) {
        (Some(look), Some(there)) => turn.say(there, &look.said())?,
        (Some(look), None) => drop(turn.add(last(id), &look.said(), None)?),
        (None, Some(there)) => turn.delete(there)?,
        (None, None) => {}
    }
    for more in looks {
        turn.delete(more)?;
    }
    Ok(())
}

/// What goes by a name goes along when that changes.
fn rename_in<T: Keeps>(
    turn: &mut Turn,
    digits: u8,
    renames: impl Fn(&mut T) -> bool,
) -> Result<(), Trouble> {
    let Some(section) = turn.section_id(T::PATH)? else {
        return Ok(());
    };
    for one in turn.under(Some(section), false)? {
        let Is::Piece(said) = &one.is else {
            continue;
        };
        let at: Vec<String> = T::PATH.iter().map(|name| (*name).into()).collect();
        let before = Set::of(said);
        let read = T::read(&Of {
            set: &before,
            // Its own day isn't changed, so which one it is doesn't matter here.
            day: one.date.or(Some(Date::MIN)),
            at: &at,
            digits,
            // No weight goes by a name.
            unit: Unit::Kg,
        });
        let Some(mut is) = read else {
            continue;
        };
        if renames(&mut is) {
            let mut set = is.write(digits).0;
            if let Some(began) = before
                .one(money::ANCHOR)
                .filter(|_| set.one(money::ANCHOR).is_some())
            {
                set = set.put(money::ANCHOR, began);
            }
            turn.say(one.id, &set.with_rest(&before, T::NAMES).said())?;
        }
    }
    Ok(())
}

fn remove_all<T>(turn: &mut Turn, all: &[Kept<T>]) -> Result<(), Trouble> {
    for one in all {
        turn.delete(one.id.parse().map_err(|_| GONE)?)?;
    }
    Ok(())
}

/// The ones that came with Bombers are only in the notes once the user changes any.
fn keep_first_moods(turn: &mut Turn, there: &[Kept<Mood>]) -> Result<(), Trouble> {
    if there.is_empty() {
        for mood in moods::first() {
            add(turn, &mood.is, 2)?;
        }
    }
    Ok(())
}

/// What the look can't have meant.
fn is_right(piece: &Piece) -> Result<(), Trouble> {
    let is_named = |name: &str| {
        if name.trim().is_empty() {
            return Err(Trouble::from("It needs a name"));
        }
        Ok(())
    };
    match piece {
        Piece::Event(event) => is_named(&event.name),
        Piece::Todo(todo) => is_named(&todo.name),
        Piece::FoodKind(kind) => is_named(&kind.name),
        Piece::Eaten(eaten) => is_named(&eaten.food),
        Piece::Planned(planned) => is_named(&planned.what),
        Piece::FoodGoal(_) | Piece::Weight(_) => Ok(()),
        Piece::Exercise(Exercise { name, .. }) | Piece::Lifted(Lifted { name, .. }) => {
            is_named(name)?;
            Ok(fitness::is_exercise(name)?)
        }
        Piece::Habit(habit) => is_named(&habit.name),
        Piece::Aim(Aim { amount, steps, .. }) => {
            let is_odd =
                |steps: &parts::Steps| !(steps.by > 0.0 && steps.to >= 0.0) || steps.every == 0;
            if !(amount.is_finite() && *amount >= 0.0) || steps.as_ref().is_some_and(is_odd) {
                return Err("That can't be a goal".into());
            }
            Ok(())
        }
        Piece::Mood(mood) => is_named(&mood.name),
        Piece::Felt(felt) if felt.moods.is_empty() && felt.note.is_none() => {
            Err("Pick a mood first".into())
        }
        Piece::Felt(_) => Ok(()),
        Piece::Currency(currency) if !money::is_currency(&currency.code) => {
            Err("A currency has three letters, such as EUR".into())
        }
        Piece::Currency(_) => Ok(()),
        Piece::Account(account) => is_named(&account.name),
        Piece::Paid(paid) => is_named(&paid.account),
        Piece::Budget(budget) => is_named(&budget.what_for),
        Piece::Goal(goal) => is_named(&goal.name),
        Piece::Bill(bill) => is_named(&bill.name),
        Piece::Reminder(reminder) => is_named(&reminder.name),
        Piece::Place(Place { zone, .. }) if !times::is_zone(zone) => {
            Err("There is no such place for a clock".into())
        }
        Piece::Place(place) => is_named(&place.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paid(turn: &mut Turn, coin: Option<&str>, amount: i64) -> Result<(), Trouble> {
        let mut write = Write {
            lock: &Lock::default(),
            today: Date::constant(2026, 7, 1),
            coin,
            units: &Units::default(),
            made: Vec::new(),
        };
        let paid = Paid {
            day: write.today,
            account: "Bank".into(),
            amount,
            what_for: None,
            note: None,
            to: None,
        };
        write.does(turn, &parts::Write::New(Piece::Paid(paid)))?;
        Ok(())
    }

    fn book(coin: &[Option<&str>]) -> (Vec<String>, Vec<i64>) {
        let folder = tempfile::tempdir().unwrap();
        let mut things = Things::open(&folder.path().join("termina.db")).unwrap();
        for coin in coin {
            let paid = things.change(SystemTime::now(), |turn| paid(turn, *coin, 1250));
            paid.unwrap_or_else(|why: Trouble| panic!("{}", why.0));
        }
        let book = Book {
            things: &things,
            lock: &Lock::default(),
            today: Date::constant(2026, 7, 1),
            coin: *coin.last().unwrap(),
            units: &Units::default(),
        };
        let codes = book.all::<Currency>().unwrap().into_iter();
        let digits = book.digits().unwrap();
        let (paid, unread) = book.between::<Paid>(book.ever(), digits).unwrap();
        assert_eq!(unread, 0);
        let paid = paid.into_iter().map(|one| one.is.amount).collect();
        (codes.map(|one| one.is.code).collect(), paid)
    }

    #[test]
    fn money_is_in_what_windows_had_with_the_first_amount_and_stays_so() {
        let both = vec![1250, 1250];
        // Yen have no digits after the point, and euros two.
        let (codes, paid) = book(&[Some("JPY"), Some("EUR")]);
        assert_eq!((codes, &paid), (vec!["JPY".to_owned()], &both));
        // Amounts from before anything said what they are in stay the same too.
        let (codes, paid) = book(&[None, Some("JPY")]);
        assert_eq!((codes, &paid), (vec![], &both));
        let (codes, paid) = book(&[None, Some("USD")]);
        assert_eq!((codes, &paid), (vec!["USD".to_owned()], &both));
    }
}
