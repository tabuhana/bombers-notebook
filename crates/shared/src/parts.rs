//! The parts, which are the pre-built apps: what they show of the user's notes, and how they change them. All of it
//! is in Termina, so `tatl` sees the same.

use jiff::Timestamp;
use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};

use crate::Colour;

pub const CALENDAR: &str = "calendar";
pub const FITNESS: &str = "fitness";
pub const HABITS: &str = "habits";
pub const MOODS: &str = "moods";
pub const MONEY: &str = "money";
pub const CLOCK: &str = "clock";
pub const NOTEBOOK: &str = "notebook";

/// Something the user wrote, with what it is changed by.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept<T> {
    pub id: String,
    pub is: T,
}

/// Any one thing the user can write in a part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Piece {
    Event(Event),
    Todo(Todo),
    FoodKind(FoodKind),
    Eaten(Eaten),
    Planned(Planned),
    FoodGoal(FoodGoal),
    Exercise(Exercise),
    Lifted(Lifted),
    Weight(Weight),
    Habit(Habit),
    Aim(Aim),
    Mood(Mood),
    Felt(Felt),
    Currency(Currency),
    Account(Account),
    Paid(Paid),
    Budget(Budget),
    Goal(Goal),
    Bill(Bill),
    Reminder(Reminder),
    Place(Place),
}

impl Piece {
    /// The part it belongs to, among what can be opened and locked.
    pub fn section(&self) -> &'static str {
        match self {
            Self::Event(_) | Self::Todo(_) => CALENDAR,
            Self::FoodKind(_)
            | Self::Eaten(_)
            | Self::Planned(_)
            | Self::FoodGoal(_)
            | Self::Exercise(_)
            | Self::Lifted(_)
            | Self::Weight(_) => FITNESS,
            Self::Habit(_) | Self::Aim(_) => HABITS,
            Self::Mood(_) | Self::Felt(_) => MOODS,
            Self::Currency(_)
            | Self::Account(_)
            | Self::Paid(_)
            | Self::Budget(_)
            | Self::Goal(_)
            | Self::Bill(_) => MONEY,
            Self::Reminder(_) | Self::Place(_) => CLOCK,
        }
    }
}

/// One change. All that is asked for at once is done together or not at all, and one undo takes
/// it back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Write {
    New(Piece),
    /// In place of what was there.
    Change {
        id: String,
        to: Piece,
    },
    /// Also a page, with all that is in it.
    Remove {
        id: String,
    },
    /// What was done of a habit on a day, in place of what was said before. None is nothing,
    /// and 1 is done for one that isn't counted.
    Tick {
        habit: String,
        day: Date,
        count: Option<f64>,
    },
    /// A bill was paid: it goes in the book, and the bill moves to its next day.
    PayBill {
        bill: String,
        day: Date,
    },
    Note(Note),
}

impl Write {
    /// None when it depends on what the id is of.
    pub fn section(&self) -> Option<&'static str> {
        match self {
            Self::New(piece) | Self::Change { to: piece, .. } => Some(piece.section()),
            Self::Tick { .. } => Some(HABITS),
            Self::PayBill { .. } => Some(MONEY),
            Self::Note(_) => Some(NOTEBOOK),
            Self::Remove { .. } => None,
        }
    }
}

// Calendar

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Calendar {
    /// One that repeats is there for each of its days, with the same id.
    pub events: Vec<OnDay<Event>>,
    /// What still has to be done, and what was done on these days.
    pub todos: Vec<Kept<Todo>>,
    /// What the other parts have on these days, but for what is locked.
    pub others: Vec<Other>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OnDay<T> {
    pub day: Date,
    pub id: String,
    pub is: T,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Other {
    pub day: Date,
    pub time: Option<Time>,
    /// The part it is from.
    pub section: String,
    pub name: String,
    pub colour: Option<Colour>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub name: String,
    /// The first, for one that repeats.
    pub day: Date,
    pub time: Option<Time>,
    /// Before `time`, it is on the day after.
    pub until: Option<Time>,
    /// For one of several days, all of them count.
    #[serde(default)]
    pub last_day: Option<Date>,
    pub place: Option<String>,
    pub colour: Option<Colour>,
    pub every: Option<Every>,
    /// The last day it can be on.
    #[serde(default)]
    pub ends: Option<Date>,
    /// Days it isn't on, though it would be.
    #[serde(default)]
    pub skips: Vec<Date>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Every {
    Day,
    /// Monday to Friday.
    Weekday,
    Week,
    TwoWeeks,
    Month,
    Year,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    pub name: String,
    pub list: Option<String>,
    pub by: Option<Date>,
    /// The day it was done.
    pub done: Option<Date>,
}

// Fitness

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Amounts {
    pub calories: f64,
    /// In grams, and so are the other two.
    pub protein: f64,
    pub carbs: f64,
    pub fat: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Food {
    pub kinds: Vec<Kept<FoodKind>>,
    pub eaten: Vec<Kept<Eaten>>,
    pub planned: Vec<Kept<Planned>>,
    pub goal: Option<Kept<FoodGoal>>,
    /// Added up, for each day something was eaten.
    pub days: Vec<FoodDay>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoodDay {
    pub day: Date,
    pub amounts: Amounts,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoodKind {
    pub name: String,
    /// Such as `100 g`.
    pub serving: String,
    /// In one serving.
    pub amounts: Amounts,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Eaten {
    pub day: Date,
    pub meal: Meal,
    pub food: String,
    pub servings: f64,
    /// In all of it, as it was then. The kind can change later, or go.
    pub amounts: Amounts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Meal {
    Breakfast,
    Lunch,
    Dinner,
    Snack,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Planned {
    pub day: Date,
    pub meal: Meal,
    pub what: String,
}

/// For each day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoodGoal {
    pub amounts: Amounts,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Workouts {
    pub plan: Vec<Kept<Exercise>>,
    pub lifted: Vec<Kept<Lifted>>,
    pub weights: Vec<Kept<Weight>>,
    /// The heaviest there ever was of each exercise.
    pub best: Vec<Lifted>,
}

/// A line of the plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Exercise {
    pub name: String,
    /// Such as `Push`, for the ones that are done together.
    #[serde(default)]
    pub routine: Option<String>,
    /// None for one that is done on any day.
    pub on: Option<Weekday>,
    pub sets: u32,
    pub reps: u32,
    /// From `reps` up to this many.
    #[serde(default)]
    pub reps_to: Option<u32>,
    pub weight: Option<Heavy>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

/// One set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lifted {
    pub day: Date,
    pub name: String,
    pub reps: u32,
    pub weight: Option<Heavy>,
}

/// Of the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Weight {
    pub day: Date,
    pub weight: Heavy,
}

/// As it was typed, and it stays so. Which one it is shown in is the setting `weight`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Heavy {
    pub much: f64,
    pub unit: Unit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Unit {
    Kg,
    Lb,
}

impl Unit {
    pub fn read(word: &str) -> Option<Self> {
        match word.to_lowercase().as_str() {
            "kg" | "kgs" | "kilo" | "kilos" => Some(Self::Kg),
            "lb" | "lbs" | "pound" | "pounds" => Some(Self::Lb),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Kg => "kg",
            Self::Lb => "lb",
        }
    }

    fn kilos(self) -> f64 {
        match self {
            Self::Kg => 1.0,
            Self::Lb => 0.453_592_37,
        }
    }
}

impl Heavy {
    /// `60kg`, `135 lb`, `62,5`. Only a number is in `unit`, which is the setting.
    pub fn read(typed: &str, unit: Unit) -> Option<Self> {
        let typed = typed.trim();
        let (much, unit) = match typed.find(char::is_alphabetic) {
            Some(at) => (&typed[..at], Unit::read(&typed[at..])?),
            None => (typed, unit),
        };
        let much: f64 = much.trim().replace(',', ".").parse().ok()?;
        (much.is_finite() && much >= 0.0).then_some(Self { much, unit })
    }

    pub fn kilos(self) -> f64 {
        self.much * self.unit.kilos()
    }

    /// The same to look at, to a tenth. What is in that unit already stays as it was typed.
    pub fn shown_in(self, unit: Unit) -> Self {
        if unit == self.unit {
            return self;
        }
        let much = (self.kilos() / unit.kilos() * 10.0).round() / 10.0;
        Self { much, unit }
    }
}

impl std::fmt::Display for Heavy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.much, self.unit.word())
    }
}

// Habits

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Habits {
    pub habits: Vec<HabitDays>,
    /// All of them together, for each day that has anything.
    pub total: Vec<HabitDay>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HabitDays {
    pub habit: Kept<Habit>,
    /// The one that counts today is the last that has begun.
    pub aims: Vec<Kept<Aim>>,
    /// A day that isn't in it has nothing said about it.
    pub days: Vec<HabitDay>,
    /// Days in a row that were met, up to today or yesterday.
    pub streak: u32,
    pub best_streak: u32,
    /// All the days that were ever met, however long ago.
    pub kept: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HabitDay {
    pub day: Date,
    pub count: f64,
    /// From 0 to 1, for how strong its square is.
    pub share: f64,
    pub is_met: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Habit {
    pub name: String,
    pub colour: Option<Colour>,
    /// Such as `glasses`, for one that is counted.
    pub unit: Option<String>,
}

/// How much of a habit there should be each day. A new one never changes how the days before
/// it are judged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Aim {
    pub habit: String,
    pub from: Date,
    pub amount: f64,
    /// For something to do less of. Then it is the most there may be.
    pub is_most: bool,
    /// Little by little to another amount.
    pub steps: Option<Steps>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Steps {
    pub to: f64,
    pub by: f64,
    /// So many days between two steps.
    pub every: u32,
}

// Moods

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Moods {
    pub moods: Vec<Kept<Mood>>,
    pub felt: Vec<Kept<Felt>>,
    /// All of `moods` by their ids, the most felt first, and how many times each ever was.
    pub most: Vec<(String, u32)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mood {
    pub name: String,
    pub colour: Colour,
    pub face: String,
    pub feel: Feel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Feel {
    Good,
    Neither,
    Bad,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Felt {
    pub day: Date,
    pub time: Option<Time>,
    /// By name. One that is gone from the moods stays here.
    pub moods: Vec<String>,
    pub note: Option<String>,
}

// Money. Every amount is in the smallest coin there is, so nothing is ever rounded.

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Money {
    /// What every amount is in, such as `EUR`: the one below, or what Windows has until there is
    /// one. None when neither says.
    pub coin: Option<String>,
    /// Picked by the user, or kept with the first amount, so that it stays when Windows changes.
    pub currency: Option<Kept<Currency>>,
    /// How many digits come after the point.
    pub digits: u8,
    pub accounts: Vec<Balance>,
    pub paid: Vec<Kept<Paid>>,
    /// With what was spent of each this month.
    pub budgets: Vec<Spent>,
    pub goals: Vec<Kept<Goal>>,
    pub bills: Vec<Kept<Bill>>,
    /// Of all of this month's budgets, what isn't spent. None without a budget.
    pub left: Option<i64>,
    /// Lines in it that no amount could be read from. They are in the notebook, and count for
    /// nothing.
    pub unread: u32,
}

/// Such as `EUR`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Currency {
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Balance {
    pub account: Kept<Account>,
    pub now: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    /// What was in it at first. Below nothing for what is owed.
    pub began: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paid {
    pub day: Date,
    pub account: String,
    /// Below nothing when it was spent.
    pub amount: i64,
    pub what_for: Option<String>,
    pub note: Option<String>,
    /// Moved to another account of the user's, so neither spent nor earned. The amount is then
    /// below nothing too.
    pub to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spent {
    pub budget: Kept<Budget>,
    pub spent: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Budget {
    pub what_for: String,
    pub a_month: i64,
    pub colour: Option<Colour>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Goal {
    pub name: String,
    pub amount: i64,
    pub saved: i64,
}

/// Or a payday, when the amount is above nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bill {
    pub name: String,
    pub amount: i64,
    pub account: String,
    pub what_for: Option<String>,
    pub next: Date,
    pub every: Every,
}

// Clock

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Clock {
    pub timers: Vec<Timer>,
    /// The last one that rang, with when. It is there until another is started, or it is stopped.
    pub rang: Option<Timer>,
    pub focus: Option<Focus>,
    pub reminders: Vec<Kept<Reminder>>,
    pub places: Vec<Kept<Place>>,
}

/// It rings by itself, also with the window closed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Timer {
    pub id: String,
    pub name: String,
    /// All of it, in seconds.
    pub long: u64,
    pub runs: Runs,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Runs {
    Until(Timestamp),
    /// Paused, with this many seconds left.
    Left(u64),
}

/// Pomodoro. Its lengths are settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Focus {
    pub is_break: bool,
    /// How many were finished since it was started.
    pub done: u32,
    /// All of this stretch, in seconds.
    pub long: u64,
    pub runs: Runs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Timing {
    Timer {
        name: String,
        seconds: u64,
    },
    Pause {
        id: String,
    },
    Resume {
        id: String,
    },
    Stop {
        id: String,
    },
    /// Begins, or goes on.
    Focus,
    PauseFocus,
    /// To the next stretch, without waiting for the end of this one.
    SkipFocus,
    StopFocus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    pub name: String,
    /// The first, for one that repeats.
    pub day: Date,
    pub time: Time,
    pub every: Option<Every>,
}

/// Somewhere with a clock of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    /// Such as `Asia/Tokyo`.
    pub zone: String,
}

/// Something the user asked to hear about: a reminder, or a timer that ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    /// The part it is from.
    pub section: String,
    pub text: String,
    /// When it was for. Bombers may have been off then.
    pub at: Timestamp,
}

// One line, for wherever something can be typed.

/// What a line could be, the most likely first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meant {
    /// In plain words, such as `Friday 1 January at 14:30`.
    pub says: String,
    pub writes: Vec<Write>,
}

// Notebook

/// Every page there is, without what is on it: for the list at the side, and the graph.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pages {
    pub pages: Vec<PageLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageLine {
    pub id: String,
    /// The names down to it, its own last. A page can be in several places, and is here for each.
    pub path: Vec<String>,
    pub icon: Option<String>,
    /// The part that keeps its things in it.
    pub part: Option<String>,
    /// The pages it leads to.
    pub leads_to: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: String,
    pub path: Vec<String>,
    pub icon: Option<String>,
    /// A picture across the top, always a file on this PC.
    pub picture: Option<String>,
    /// In order.
    pub blocks: Vec<Block>,
    /// What the user drew on it, in turn.
    pub strokes: Vec<Kept<Stroke>>,
    /// What links here.
    pub linked: Vec<LinkedFrom>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub id: String,
    pub is: BlockIs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BlockIs {
    /// Markdown: a paragraph, a heading, a task, a table and so on. `[[Name]]` leads to a page.
    Text(String),
    /// Names with their values, as `tatl` keeps them.
    Details(Vec<(String, Vec<String>)>),
    Page {
        name: String,
        icon: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkedFrom {
    pub page: String,
    pub path: Vec<String>,
    /// None for pages that `tatl` linked as a whole.
    pub block: Option<String>,
    pub text: String,
}

/// Something the notebook found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub id: String,
    /// The page it is on.
    pub page: Option<String>,
    pub path: Vec<String>,
    /// The day it is about, or else the day it was written.
    pub day: Option<Date>,
    pub text: String,
}

/// Where something goes on a page. None is the top, which only has pages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub page: Option<String>,
    pub order: Order,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Order {
    First,
    Last,
    /// A block of that same page.
    Before(String),
    After(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Note {
    NewPage {
        at: Spot,
        name: String,
    },
    /// Every link to it changes with it.
    Rename {
        page: String,
        name: String,
    },
    /// None has none.
    Dress {
        page: String,
        icon: Option<String>,
        picture: Option<String>,
    },
    Block {
        at: Spot,
        text: String,
    },
    Say {
        block: String,
        text: String,
    },
    /// New ones, such as `tags` with two words. A name is one word, and none is `date`, `icon`
    /// or `picture`.
    Details {
        at: Spot,
        names: Vec<(String, Vec<String>)>,
    },
    /// All that these say now, in place of before. With none left they are gone.
    SayDetails {
        block: String,
        names: Vec<(String, Vec<String>)>,
    },
    /// A block or a page. `from` is the page it leaves.
    Move {
        id: String,
        from: Option<String>,
        to: Spot,
    },
    /// These come after all that is drawn there.
    Draw {
        page: String,
        strokes: Vec<Stroke>,
    },
    /// Takes these away as a whole, by their ids. Whatever was drawn after them stays.
    Undraw {
        page: String,
        strokes: Vec<String>,
    },
}

/// One line of a pen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub pen: Pen,
    /// None is the colour the text has, in whichever theme. An eraser has none.
    pub colour: Option<Colour>,
    /// How well it covers, from 0 to 1.
    pub cover: f32,
    pub width: f32,
    /// The block it was drawn on. Its points are from that block's corner at the top left, so
    /// it goes along when the block moves. None is the page's own corner.
    pub on: Option<String>,
    /// In turn: across, down, and how hard the pen was pressed, from 0 to 1. A line, a box and an
    /// oval have two, for their corners, and a fill has one.
    pub points: Vec<f32>,
}

/// `soft` is how much of its width fades at the edge, and `flow` how much each dab leaves, both
/// from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Pen {
    Pen,
    Marker,
    Brush {
        soft: f32,
        flow: f32,
    },
    /// Takes away what was drawn before it, never the text.
    Eraser {
        soft: f32,
        flow: f32,
    },
    Line,
    Box {
        is_filled: bool,
    },
    Oval {
        is_filled: bool,
    },
    /// Fills what its point is in, going by what was drawn before it. It stops where that differs
    /// by more than `within`, from 0 to 100, and at the edges of a sheet this big.
    Fill {
        within: u8,
        across: f32,
        down: f32,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_weight_keeps_its_unit_and_is_shown_in_the_other() {
        let read = |typed: &str| Heavy::read(typed, Unit::Lb).map(|heavy| heavy.to_string());
        for (typed, is) in [
            ("135lb", "135 lb"),
            ("60 kg", "60 kg"),
            ("62,5KG", "62.5 kg"),
            ("135", "135 lb"),
        ] {
            assert_eq!(read(typed).as_deref(), Some(is), "{typed}");
        }
        for wrong in ["", "kg", "60 cm", "60 kg x", "-5", "NaN"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
        let heavy = Heavy::read("60 kg", Unit::Lb).unwrap();
        assert_eq!(heavy.shown_in(Unit::Lb).to_string(), "132.3 lb");
        assert_eq!(heavy.shown_in(Unit::Kg), heavy);
        let heavy = Heavy::read("135", Unit::Lb).unwrap();
        assert_eq!(heavy.shown_in(Unit::Kg).to_string(), "61.2 kg");
    }
}
