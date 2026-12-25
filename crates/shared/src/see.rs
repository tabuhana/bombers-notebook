//! What a look can show that Bombers knows: the parts, the music, the weather and this PC.

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::parts::{
    CALENDAR, CLOCK, Calendar, Clock, FITNESS, Food, HABITS, Habits, Line, MONEY, MOODS, Meant,
    Money, Moods, NOTEBOOK, Page, Pages, Workouts,
};
use crate::{EVERYTHING, GAMES, Song};

/// Something a look has on the screen right now, small or full.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum See {
    /// Both days are in it, here and below.
    Calendar {
        from: Date,
        to: Date,
    },
    Food {
        from: Date,
        to: Date,
    },
    Workouts {
        from: Date,
        to: Date,
    },
    Habits {
        from: Date,
        to: Date,
    },
    Moods {
        from: Date,
        to: Date,
    },
    Money {
        from: Date,
        to: Date,
    },
    Clock,
    /// When each game was last played.
    Played,
    /// Something that is the same for everybody and comes from Astral, such as `game/chess` or
    /// `fuse`. Whoever looks has it fetched, and has to go on looking for as long as it is open.
    Fetched {
        thing: String,
    },
    /// Every page there is.
    Pages,
    /// One of them, by its id.
    Page {
        id: String,
    },
    /// What the notebook finds for these words.
    Found {
        words: String,
    },
    /// What a line could be that somebody is typing.
    Meant {
        line: String,
    },
    Weather,
    /// The rain around the town.
    WeatherMap,
    /// Towns by name, to pick the one the weather is for.
    Towns {
        words: String,
    },
    /// What is on, and how it is played.
    Music,
    /// All that is on the list. Apart, because it can be long.
    Songs,
    Stations,
    /// How the music looks, 30 times a second.
    Spectrum,
    /// Once a second.
    Monitor,
}

impl See {
    /// What it belongs to, among what can be opened and locked.
    pub fn section(&self) -> &'static str {
        match self {
            See::Calendar { .. } => CALENDAR,
            See::Food { .. } | See::Workouts { .. } => FITNESS,
            See::Habits { .. } => HABITS,
            See::Moods { .. } => MOODS,
            See::Money { .. } => MONEY,
            See::Clock => CLOCK,
            See::Played => GAMES,
            See::Fetched { thing } => match thing.split('/').next() {
                Some("game" | "console") => GAMES,
                Some("weather") => "weather",
                _ => EVERYTHING,
            },
            See::Pages | See::Page { .. } | See::Found { .. } => NOTEBOOK,
            See::Meant { .. } => EVERYTHING,
            See::Weather | See::WeatherMap | See::Towns { .. } => "weather",
            See::Music | See::Songs | See::Stations | See::Spectrum => "music",
            See::Monitor => "monitor",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Seen {
    Calendar(Calendar),
    Food(Food),
    Workouts(Workouts),
    Habits(Habits),
    Moods(Moods),
    Money(Money),
    Clock(Clock),
    /// The last one first.
    Played(Vec<Played>),
    Fetched(Fetched),
    Pages(Pages),
    /// None when it is gone.
    Page(Option<Page>),
    Found(Vec<Line>),
    Meant(Vec<Meant>),
    Weather(Weather),
    WeatherMap(WeatherMap),
    Towns(Vec<Town>),
    Music(Music),
    Songs(Songs),
    Stations(Stations),
    /// From low to high, each from 0 to 1.
    Spectrum(Vec<f32>),
    Monitor(Monitor),
    /// Its section is locked, and this is all there is to know.
    Locked,
    /// It can't be had, and why in plain words.
    Trouble(String),
}

/// Every game that says it can be heard is in it, for as long as it is known.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Played {
    /// The one its sound has.
    pub id: String,
    /// When it was opened or closed last.
    pub at: Timestamp,
    pub is_open: bool,
}

/// It is here, or on its way, or it isn't and says why. Nothing of these is before the first word.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Fetched {
    /// Where it is, once it is whole. Only to read and run: what the user makes is never in it.
    pub folder: Option<String>,
    /// The folders of all that it needs, by what they are.
    pub needs: BTreeMap<String, String>,
    /// How many bytes are here, of how many.
    pub far: Option<(u64, u64)>,
    /// Why it isn't coming, in one line. It is tried again by itself.
    pub trouble: Option<String>,
}

// Weather. It has to say "Weather data by Open-Meteo.com" near it, with a link there: that is what
// using it costs. Always Celsius and km/h. Which ones are shown are the settings `degrees` and
// `distance`, and how a time looks everywhere is `hours`.

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Weather {
    pub place: String,
    /// Whose clock it has, such as `Europe/Berlin`.
    pub zone: String,
    /// When it was asked for.
    pub at: Timestamp,
    pub now: Now,
    /// The next 48, on the place's own clock.
    pub hours: Vec<Hour>,
    /// All of the first of `days`, from midnight to midnight, also what is over.
    pub today: Vec<Hour>,
    /// Today and the nine after it.
    pub days: Vec<Day>,
}

impl Weather {
    /// What the clock says there.
    pub fn clock(&self, at: Timestamp) -> DateTime {
        let zone = TimeZone::get(&self.zone);
        zone.unwrap_or(TimeZone::UTC).to_datetime(at)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Town {
    pub name: String,
    /// Such as `Bavaria, Germany`.
    pub within: String,
    pub north: f64,
    pub east: f64,
}

/// Rows from north to south that are equally far apart in degrees, and so are its columns from
/// west to east. `east` can be more than 180, or `west` less than -180, past the date line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeatherMap {
    /// It is in the middle.
    pub town: Town,
    /// When it was asked for.
    pub at: Timestamp,
    /// How many there are in a row.
    pub across: usize,
    /// Where the first and the last points are.
    pub north: f64,
    pub south: f64,
    pub west: f64,
    pub east: f64,
    pub hours: Vec<Timestamp>,
    /// For each of the hours, row by row: millimetres in the hour before it.
    pub rain: Vec<Vec<f32>>,
    /// None yet the first time: they come from Astral.
    pub lines: Vec<Outline>,
    /// Why there are none, in one line.
    pub no_lines: Option<String>,
}

/// One line under the rain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outline {
    pub of: OutlineOf,
    /// How far across and how far down each point is: 0, 0 is the first point of the rain and
    /// 1, 1 the last. The ends of a line can be outside.
    pub points: Vec<(f32, f32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutlineOf {
    /// Of the sea.
    Shore,
    Lake,
    /// Between countries.
    Border,
    /// Between countries that don't agree on it, usually dashed.
    Disputed,
    Province,
}

impl Town {
    pub fn is_a_place(&self) -> bool {
        (-90.0..=90.0).contains(&self.north) && (-180.0..=180.0).contains(&self.east)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Now {
    pub sky: Sky,
    pub is_day: bool,
    pub degrees: f64,
    pub feels: f64,
    pub humidity: f64,
    pub wind: f64,
    /// Where it comes from, in degrees from north.
    pub wind_from: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hour {
    pub day: Date,
    pub time: Time,
    pub sky: Sky,
    pub is_day: bool,
    pub degrees: f64,
    /// The chance of rain or snow, from 0 to 100.
    pub wet: f64,
    /// How much of it came or comes in the hour before, in millimetres. Snow counts as the water
    /// it melts to.
    pub rain: f64,
    pub wind: f64,
    /// As in `Now`.
    pub wind_from: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Day {
    pub day: Date,
    pub sky: Sky,
    pub high: f64,
    pub low: f64,
    pub wet: f64,
    pub wind: f64,
    pub sunrise: Option<Time>,
    pub sunset: Option<Time>,
    pub moon: Moon,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Moon {
    /// At noon, from 0 to 1: new at 0, half and growing at 0.25, full at 0.5, half and going at
    /// 0.75. The growing one is lit on the right in the north, and on the left in the south.
    pub phase: f64,
    /// It is some 50 minutes later each day, so now and then a day has none. When it sets before it
    /// rises, it is up at midnight.
    pub rise: Option<Time>,
    pub set: Option<Time>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sky {
    Clear,
    Partly,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Storm,
}

// Music

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Music {
    /// A station that says its songs has the song here, and its own name as the album.
    pub now: Option<Track>,
    /// Which one it is on the list.
    pub index: Option<usize>,
    pub is_playing: bool,
    /// It should play, and isn't heard yet.
    pub is_loading: bool,
    /// A station, or anything else without an end. It can't be moved in.
    pub is_live: bool,
    /// Why it is silent, when it should play.
    pub trouble: Option<String>,
    /// How far it is, in seconds, when `at` was said.
    pub position: f64,
    pub at: Option<Timestamp>,
    pub next: Option<Track>,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// 1 is as it was made.
    pub speed: f32,
    /// Ten, from low to high, each from -12 to 12.
    pub bands: Vec<f32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Songs {
    pub list: Vec<Track>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stations {
    /// What was last looked for.
    pub found: Vec<Track>,
    /// The ones the user keeps, and songs too.
    pub kept: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Where it plays from: an address, or a file on this PC.
    pub from: String,
    pub song: Song,
    pub album: Option<String>,
    /// A picture, always a file on this PC.
    pub cover: Option<String>,
    /// In seconds. A station has none.
    pub length: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tune {
    /// In place of the list, from this one on.
    Play {
        list: Vec<Track>,
        from: usize,
    },
    /// Files, folders and links, after what is there.
    Add(Vec<String>),
    Drop {
        index: usize,
    },
    Jump {
        index: usize,
    },
    Seek {
        seconds: f64,
    },
    Shuffle(bool),
    Repeat(Repeat),
    Speed(f32),
    Bands(Vec<f32>),
    /// Stations by name, kind or country. No words are the ones most listened to.
    Find {
        words: String,
    },
    Keep(Track),
    Forget {
        from: String,
    },
}

// The monitor. Bytes, and what is used from 0 to 100.

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    pub processor: Processor,
    pub memory: Room,
    pub graphics: Vec<Graphics>,
    pub disks: Vec<Disk>,
    /// Each second.
    pub down: u64,
    pub up: u64,
    /// Seconds since this PC was started.
    pub on_for: u64,
    /// The ones that do the most, first.
    pub programs: Vec<Program>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Processor {
    pub name: String,
    pub used: f32,
    pub cores: Vec<f32>,
    /// In Celsius, and rough. Many PCs don't tell a normal program.
    pub heat: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    pub used: u64,
    pub all: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Graphics {
    pub name: String,
    pub used: f32,
    pub memory: Room,
    pub heat: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Disk {
    pub name: String,
    pub room: Room,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Program {
    pub name: String,
    /// How many run under that name.
    pub count: u32,
    pub used: f32,
    pub memory: u64,
}
