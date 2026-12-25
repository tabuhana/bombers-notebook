//! What the user has chosen. Only that is in the file; the rest starts as it says here.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Result;
use shared::{Chosen, Do, Key, Theme, Value, WINDOWS, typed};
use toml::{Table, Value as Saved};

use crate::clock::Lengths;
use crate::{keys, themes};

pub struct Setting {
    pub id: &'static str,
    pub name: &'static str,
    pub words: &'static str,
    pub kind: Kind,
    starts: Starts,
}

pub enum Kind {
    Theme,
    /// Whichever this PC has.
    Speakers,
    /// Whichever are connected, and which of its models.
    Ai,
    /// Its id, its name, and what else it can be found by.
    One(&'static [(&'static str, &'static str, &'static str)]),
    Number(f64, f64),
}

enum Starts {
    Word(&'static str),
    Number(f64),
    /// Each material remembers its own.
    Numbers(Each<f64>),
    Words(Each<&'static str>),
    /// Glass has it, and nothing else does.
    OfGlass(f64),
}

struct Each<T> {
    solid: T,
    glass: T,
    terminal: T,
}

/// Whether it stays on, with its icon by the clock, once the window is closed.
pub const BACKGROUND: &str = "background";
/// How long nothing happens before what is locked closes. The look counts, as it knows.
pub const LOCK_AFTER: &str = "lock-after";
/// Whether reminders and timers can be heard.
pub const BELL: &str = "bell";
/// Of Pomodoro, in minutes.
pub const FOCUS: &str = "focus-length";
pub const BREAK: &str = "break-length";
pub const LONG_BREAK: &str = "long-break-length";
/// How they are written. Each is as Windows has it until the user picks one.
pub const DEGREES: &str = "degrees";
pub const CELSIUS: &str = "celsius";
pub const FAHRENHEIT: &str = "fahrenheit";
pub const DISTANCE: &str = "distance";
pub const KILOMETRES: &str = "kilometres";
pub const MILES: &str = "miles";
pub const WEIGHT: &str = "weight";
pub const HOURS: &str = "hours";
pub const ALL_DAY: &str = "24";
pub const TWELVE: &str = "12";
/// The day it starts on.
pub const WEEK: &str = "week";
pub const MONDAY: &str = "monday";
pub const SUNDAY: &str = "sunday";
pub const SATURDAY: &str = "saturday";
pub const DATES: &str = "dates";
pub const DAY_FIRST: &str = "day-first";
pub const MONTH_FIRST: &str = "month-first";
pub const YEAR_FIRST: &str = "year-first";
const AS_WINDOWS: (&str, &str, &str) = (WINDOWS, "As Windows has it", "same usual default");
/// Whether it starts with Windows.
pub const STARTUP: &str = "startup";
pub const ON: &str = "on";
const OFF: &str = "off";
/// Of everything, or of one thing that can be heard.
pub const VOLUME: &str = "volume";
pub const MUTE: &str = "mute";
pub const SPEAKERS: &str = "speakers";
/// Whichever Windows uses.
pub const USUAL: &str = "usual";
/// Which AI answers, and with which model.
pub const AI: &str = "ai";
pub const NONE: &str = "none";
pub const AI_LINK: &str = "ai-link";
pub const AI_AGENT: &str = "ai-agent";
const AIS: &str = "ais";
const ITEMS: &str = "items";
const GLASS: &str = "glass";
const FROST: &str = "frost";
/// What items were before a theme said so, for when a theme that doesn't is chosen.
const BEFORE: &str = "before-theme";
pub const THEME: &str = "theme";
const KEYS: &str = "keys";
const BAR: &str = "bar";
/// What is in the bar at the bottom until the user changes it.
const FIRST_BAR: &[&str] = &[
    "apps",
    "open notebook",
    "open terminal",
    "open music",
    "game",
];

pub const ALL: &[Setting] = &[
    Setting {
        id: THEME,
        name: "Theme",
        words: "look colours dark light style",
        kind: Kind::Theme,
        starts: Starts::Word(themes::FIRST),
    },
    Setting {
        id: ITEMS,
        name: "Items",
        words: "material made of look style",
        kind: Kind::One(&[
            ("solid", "Solid", "filled plain"),
            (GLASS, "Glass", "liquid see bend acrylic"),
            ("terminal", "Terminal", "flat border lines"),
        ]),
        starts: Starts::Word("solid"),
    },
    Setting {
        id: GLASS,
        name: "Glass",
        words: "how much bend liquid acrylic see",
        kind: Kind::Number(0.0, 100.0),
        starts: Starts::OfGlass(100.0),
    },
    Setting {
        id: FROST,
        name: "Frost",
        words: "glass blur frosted acrylic",
        kind: Kind::Number(0.0, 100.0),
        starts: Starts::OfGlass(8.0),
    },
    Setting {
        id: "corners",
        name: "Corners",
        words: "round square radius",
        kind: Kind::Number(0.0, 20.0),
        starts: Starts::Numbers(Each {
            solid: 12.0,
            glass: 18.0,
            terminal: 0.0,
        }),
    },
    Setting {
        id: "border",
        name: "Border",
        words: "thick thin edge outline line",
        kind: Kind::Number(0.0, 4.0),
        starts: Starts::Numbers(Each {
            solid: 1.0,
            glass: 1.0,
            terminal: 2.0,
        }),
    },
    Setting {
        id: "gaps",
        name: "Gaps",
        words: "space between panes",
        kind: Kind::Number(2.0, 24.0),
        starts: Starts::Numbers(Each {
            solid: 8.0,
            glass: 8.0,
            terminal: 8.0,
        }),
    },
    Setting {
        id: "font",
        name: "Font",
        words: "letters text typeface",
        kind: Kind::One(&[
            ("plain", "Plain", "normal"),
            ("mono", "Mono", "terminal code"),
        ]),
        starts: Starts::Words(Each {
            solid: "plain",
            glass: "plain",
            terminal: "mono",
        }),
    },
    Setting {
        id: "bars",
        name: "Bars",
        words: "top bar floating connected frame",
        kind: Kind::One(&[
            ("inside", "Inside", "floating connected"),
            ("outside", "Outside", "frame"),
        ]),
        starts: Starts::Word("inside"),
    },
    Setting {
        id: "view",
        name: "Home view",
        words: "whiteboard board town room turn",
        kind: Kind::One(&[("flat", "Flat", "2d"), ("3d", "3D", "tiles turn")]),
        starts: Starts::Word("flat"),
    },
    Setting {
        id: "screensaver-after",
        name: "Screensaver by itself",
        words: "idle wait minutes time",
        kind: Kind::One(&[
            (OFF, "Off", "no never"),
            ("5", "After 5 minutes", ""),
            ("10", "After 10 minutes", ""),
            ("20", "After 20 minutes", ""),
            ("30", "After 30 minutes", "half an hour"),
        ]),
        starts: Starts::Word(OFF),
    },
    Setting {
        id: LOCK_AFTER,
        name: "Lock by itself",
        words: "idle wait minutes time pin private",
        kind: Kind::One(&[
            (OFF, "Off", "no never"),
            ("1", "After 1 minute", ""),
            ("5", "After 5 minutes", ""),
            ("10", "After 10 minutes", ""),
            ("30", "After 30 minutes", "half an hour"),
        ]),
        starts: Starts::Word(OFF),
    },
    Setting {
        id: VOLUME,
        name: "Volume",
        words: "sound loud quiet audio mixer level",
        kind: Kind::Number(0.0, 100.0),
        starts: Starts::Number(100.0),
    },
    Setting {
        id: MUTE,
        name: "Mute",
        words: "sound silent quiet audio off",
        kind: ON_OR_OFF,
        starts: Starts::Word(OFF),
    },
    Setting {
        id: SPEAKERS,
        name: "Speakers",
        words: "sound output headphones headset audio device",
        kind: Kind::Speakers,
        starts: Starts::Word(USUAL),
    },
    Setting {
        id: AI,
        name: "Your AI",
        words: "model assistant agent chatgpt claude gemini ollama which",
        kind: Kind::Ai,
        starts: Starts::Word(NONE),
    },
    Setting {
        id: AI_LINK,
        name: "Link can use your AI",
        words: "allow permission read apps check convert",
        kind: ON_OR_OFF,
        starts: Starts::Word(OFF),
    },
    Setting {
        id: AI_AGENT,
        name: "The Agent pane can use your AI",
        words: "allow permission talk chat ask",
        kind: ON_OR_OFF,
        starts: Starts::Word(OFF),
    },
    Setting {
        id: BELL,
        name: "Sound of reminders and timers",
        words: "bell ring clock alarm pomodoro silent",
        kind: ON_OR_OFF,
        starts: Starts::Word(ON),
    },
    Setting {
        id: FOCUS,
        name: "Focus length",
        words: "pomodoro minutes work clock",
        kind: Kind::Number(1.0, 180.0),
        starts: Starts::Number(25.0),
    },
    Setting {
        id: BREAK,
        name: "Break length",
        words: "pomodoro minutes short rest clock",
        kind: Kind::Number(1.0, 60.0),
        starts: Starts::Number(5.0),
    },
    Setting {
        id: LONG_BREAK,
        name: "Long break length",
        words: "pomodoro minutes rest clock",
        kind: Kind::Number(1.0, 120.0),
        starts: Starts::Number(15.0),
    },
    Setting {
        id: HOURS,
        name: "Hours",
        words: "time clock am pm 12 24 format",
        kind: Kind::One(&[
            AS_WINDOWS,
            (ALL_DAY, "24 hours", "military"),
            (TWELVE, "12 hours", "am pm"),
        ]),
        starts: Starts::Word(WINDOWS),
    },
    Setting {
        id: DATES,
        name: "Dates",
        words: "day month year order format",
        kind: Kind::One(&[
            AS_WINDOWS,
            (DAY_FIRST, "Day first", "31 12 european"),
            (MONTH_FIRST, "Month first", "12 31 american"),
            (YEAR_FIRST, "Year first", "2026 12 31 iso"),
        ]),
        starts: Starts::Word(WINDOWS),
    },
    Setting {
        id: WEEK,
        name: "Week starts on",
        words: "first day calendar",
        kind: Kind::One(&[
            AS_WINDOWS,
            (MONDAY, "Monday", ""),
            (SUNDAY, "Sunday", ""),
            (SATURDAY, "Saturday", ""),
        ]),
        starts: Starts::Word(WINDOWS),
    },
    Setting {
        id: DEGREES,
        name: "Degrees",
        words: "temperature weather units",
        kind: Kind::One(&[
            AS_WINDOWS,
            (CELSIUS, "Celsius", "metric c"),
            (FAHRENHEIT, "Fahrenheit", "american f"),
        ]),
        starts: Starts::Word(WINDOWS),
    },
    Setting {
        id: DISTANCE,
        name: "Distance",
        words: "wind speed weather units",
        kind: Kind::One(&[
            AS_WINDOWS,
            (KILOMETRES, "Kilometres", "metric km"),
            (MILES, "Miles", "american mph"),
        ]),
        starts: Starts::Word(WINDOWS),
    },
    Setting {
        id: WEIGHT,
        name: "Weight",
        words: "fitness gym body sets lift units",
        // The words are those of `parts::Unit`.
        kind: Kind::One(&[
            AS_WINDOWS,
            ("kg", "Kilograms", "metric kilos"),
            ("lb", "Pounds", "american lbs"),
        ]),
        starts: Starts::Word(WINDOWS),
    },
    Setting {
        id: BACKGROUND,
        name: "Run in the background",
        words: "keep running stay on icon clock tray closed",
        kind: ON_OR_OFF,
        starts: Starts::Word(ON),
    },
    Setting {
        id: STARTUP,
        name: "Start with Windows",
        words: "startup boot login computer turns on",
        kind: ON_OR_OFF,
        starts: Starts::Word(OFF),
    },
];

const ON_OR_OFF: Kind = Kind::One(&[(ON, "On", "yes"), (OFF, "Off", "no")]);

/// One that is connected. Its key is not here.
#[derive(Debug, Clone, PartialEq)]
pub struct Ai {
    pub id: String,
    pub name: String,
    pub address: String,
    pub models: Vec<String>,
}

impl Ai {
    pub fn new(name: &str, address: String, models: Vec<String>) -> Self {
        let name = name.trim();
        Self {
            // The first slash is where the model begins.
            id: typed(name).replace('/', "-"),
            name: name.into(),
            address,
            models,
        }
    }

    pub fn with(&self, model: &str) -> String {
        format!("{}/{model}", self.id)
    }
}

/// What only the user can do, in Bombers' own window. An AI or an app would let itself in.
pub fn is_the_users(id: &str) -> bool {
    needs_an_ai(id) || id == LOCK_AFTER
}

pub fn needs_an_ai(id: &str) -> bool {
    [AI, AI_LINK, AI_AGENT].contains(&id)
}

pub fn find(id: &str) -> Option<&'static Setting> {
    ALL.iter().find(|setting| setting.id == id)
}

/// Where what was chosen for one app, or one thing that can be heard, is kept.
fn own(id: &str) -> Option<&'static str> {
    match id {
        THEME => Some("app-themes"),
        VOLUME => Some("volumes"),
        MUTE => Some("muted"),
        _ => None,
    }
}

impl<T: Copy> Each<T> {
    fn of(&self, material: &str) -> T {
        match material {
            GLASS => self.glass,
            "terminal" => self.terminal,
            _ => self.solid,
        }
    }
}

impl Setting {
    fn start(&self, material: &str) -> Value {
        match &self.starts {
            Starts::Word(word) => Value::Word((*word).into()),
            Starts::Number(number) => Value::Number(*number),
            Starts::Words(each) => Value::Word(each.of(material).into()),
            Starts::Numbers(each) => Value::Number(each.of(material)),
            Starts::OfGlass(number) => Value::Number(*number),
        }
    }

    /// The material that remembers it, while items are made of `items`.
    fn material<'a>(&self, items: &'a str) -> Option<&'a str> {
        match self.starts {
            Starts::Word(_) | Starts::Number(_) => None,
            Starts::Numbers(_) | Starts::Words(_) => Some(items),
            Starts::OfGlass(_) => Some(GLASS),
        }
    }

    pub fn fits(&self, value: &Value) -> bool {
        match (&self.kind, value) {
            (Kind::Theme | Kind::Speakers | Kind::Ai, Value::Word(_)) => true,
            (Kind::One(choices), Value::Word(word)) => choices.iter().any(|(id, ..)| id == word),
            (Kind::Number(least, most), Value::Number(number)) => (*least..=*most).contains(number),
            _ => false,
        }
    }

    /// What was typed for it, which is already known to be right.
    pub fn value(&self, typed: &str) -> Value {
        match self.kind {
            Kind::Number(..) => typed
                .parse()
                .map_or(Value::Word(typed.into()), Value::Number),
            _ => Value::Word(typed.into()),
        }
    }
}

pub fn materials() -> impl Iterator<Item = &'static str> {
    let items = find(ITEMS);
    let choices = match items.map(|items| &items.kind) {
        Some(Kind::One(choices)) => *choices,
        _ => &[],
    };
    choices.iter().map(|(id, ..)| *id)
}

/// What a theme can say, and where each is.
const MADE: &[(Option<&str>, &str)] = &[(None, ITEMS), (Some(GLASS), GLASS), (Some(GLASS), FROST)];

pub struct Settings {
    file: PathBuf,
    said: Table,
    /// Found when it was opened.
    trouble: Option<String>,
}

impl Settings {
    pub fn open(folder: &Path) -> Result<Self> {
        let file = folder.join("settings.toml");
        let mut trouble = None;
        let said = match std::fs::read_to_string(&file) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Table::new(),
            Err(error) if error.kind() != std::io::ErrorKind::InvalidData => {
                return Err(error.into());
            }
            text => match text.ok().and_then(|text| text.parse().ok()) {
                Some(said) => said,
                None => {
                    // The next change would write over it, and what was chosen is still in there.
                    let aside = aside(&file);
                    std::fs::rename(&file, &aside)?;
                    trouble = Some(format!(
                        "your settings can't be read, so everything starts fresh. The old ones are in {}",
                        aside.display()
                    ));
                    Table::new()
                }
            },
        };
        Ok(Self {
            file,
            said,
            trouble,
        })
    }

    pub fn save(&self) -> Result<()> {
        let beside = self.file.with_extension("new");
        let mut new = std::fs::File::create(&beside)?;
        new.write_all(toml::to_string_pretty(&self.said)?.as_bytes())?;
        new.sync_all()?;
        drop(new);
        Ok(std::fs::rename(beside, &self.file)?)
    }

    pub fn chosen(&self, themes: &[Theme], theme_troubles: &[String]) -> Chosen {
        let mut troubles: Vec<String> =
            self.trouble.iter().chain(theme_troubles).cloned().collect();
        let items = self.word(ITEMS);
        let mut values = BTreeMap::new();
        for setting in ALL {
            let material = setting.material(&items);
            let value = match self.table(material).and_then(|said| said.get(setting.id)) {
                None => setting.start(&items),
                Some(saved) => match read(saved).filter(|value| setting.fits(value)) {
                    Some(value) => value,
                    None => {
                        troubles.push(format!("{} can't be {saved}", setting.name));
                        setting.start(&items)
                    }
                },
            };
            values.insert(setting.id.to_owned(), value);
        }
        let mut is_here = |theme: &str| {
            let is = themes.iter().any(|known| known.id == theme);
            if !is {
                troubles.push(format!("the theme {theme} isn't here any more"));
            }
            is
        };
        if let Some(Value::Word(theme)) = values.get_mut(THEME)
            && !is_here(theme)
        {
            *theme = themes::FIRST.into();
        }
        let own = own(THEME)
            .into_iter()
            .flat_map(|table| self.words_in(table));
        let own = own.filter(|(_, theme)| is_here(theme)).collect();
        let keys = keys::keys(self.words_in(KEYS), &mut troubles);
        Chosen {
            values,
            themes: own,
            keys,
            first_keys: keys::first(),
            bar: self.bar(),
            // The room has it.
            windows: BTreeMap::new(),
            troubles,
        }
    }

    /// By the user, and not only how it starts.
    pub fn is_chosen(&self, id: &str) -> bool {
        self.said.contains_key(id)
    }

    pub fn choose(&mut self, setting: &Setting, value: &Value) {
        let items = self.word(ITEMS);
        self.put(setting.material(&items), setting.id, value);
        if setting.id == ITEMS {
            // The user's own choice stays, whatever theme comes next.
            self.said.remove(BEFORE);
        }
    }

    /// A theme can say what items are made of. One that doesn't brings back what they were.
    pub fn wear(&mut self, theme: &Theme) {
        self.put(None, THEME, &Value::Word(theme.id.clone()));
        if let Some(made_of) = &theme.made_of {
            if !self.said.contains_key(BEFORE) {
                let was = MADE.iter().filter_map(|(table, id)| {
                    let was = self.table(*table)?.get(*id)?;
                    Some(((*id).to_owned(), was.clone()))
                });
                let was: Table = was.collect();
                self.said.insert(BEFORE.into(), was.into());
            }
            self.put(None, ITEMS, &Value::Word(made_of.items.clone()));
            self.put(Some(GLASS), GLASS, &Value::Number(made_of.glass));
            self.put(Some(GLASS), FROST, &Value::Number(made_of.frost));
        } else if let Some(was) = self.said.remove(BEFORE) {
            for (table, id) in MADE {
                match was.get(*id) {
                    Some(was) => drop(self.table_mut(*table).insert((*id).into(), was.clone())),
                    None => drop(self.table_mut(*table).remove(*id)),
                }
            }
        }
    }

    /// None makes it the same as the rest.
    pub fn choose_for(&mut self, id: &str, one: &str, value: Option<&Value>) {
        if let Some(table) = own(id) {
            self.put_or_take(table, one, value);
        }
    }

    /// Of everything, or of one thing.
    pub fn volume(&self, one: Option<&str>) -> f64 {
        match self.value_for(VOLUME, one) {
            Some(Value::Number(volume)) => volume,
            _ => 100.0,
        }
    }

    pub fn is_muted(&self, one: Option<&str>) -> bool {
        self.value_for(MUTE, one) == Some(Value::Word(ON.into()))
    }

    pub fn speakers(&self) -> String {
        self.word(SPEAKERS)
    }

    pub fn ais(&self) -> Vec<Ai> {
        let said = self.table(Some(AIS)).into_iter().flatten();
        let read = |(id, ai): (&String, &Saved)| {
            let word = |of: &str| Some(ai.get(of)?.as_str()?.to_owned());
            let models = ai.get("models")?.as_array()?.iter();
            Some(Ai {
                id: id.clone(),
                name: word("name")?,
                address: word("address")?,
                models: models.filter_map(|it| Some(it.as_str()?.into())).collect(),
            })
        };
        said.filter_map(read).collect()
    }

    /// The one that answers, with its model.
    pub fn ai(&self) -> Option<(Ai, String)> {
        let chosen = self.word(AI);
        let (id, model) = chosen.split_once('/')?;
        let ai = self.ais().into_iter().find(|ai| ai.id == id)?;
        ai.models
            .iter()
            .any(|known| known == model)
            .then(|| (ai, model.into()))
    }

    pub fn connect(&mut self, ai: &Ai) {
        let mut saved = Table::new();
        saved.insert("name".into(), ai.name.clone().into());
        saved.insert("address".into(), ai.address.clone().into());
        saved.insert("models".into(), ai.models.clone().into());
        inner(&mut self.said, AIS).insert(ai.id.clone(), saved.into());
        // With more models than one it costs the user's money, so they pick.
        if self.ai().is_none() {
            let only = <&[String; 1]>::try_from(ai.models.as_slice());
            let chosen = only.map_or(NONE.into(), |[model]| ai.with(model));
            self.put(None, AI, &Value::Word(chosen));
        }
    }

    pub fn disconnect(&mut self, id: &str) {
        inner(&mut self.said, AIS).remove(id);
        if self.ai().is_none() {
            self.said.remove(AI);
        }
        // The next one can be somewhere else entirely, so nothing is let in to it already.
        if self.ais().is_empty() {
            self.said.remove(AI_LINK);
            self.said.remove(AI_AGENT);
        }
    }

    fn value_for(&self, id: &str, one: Option<&str>) -> Option<Value> {
        let setting = find(id)?;
        let said = match one {
            Some(one) => self.table(own(id))?.get(one),
            None => self.said.get(id),
        };
        said.and_then(read).filter(|value| setting.fits(value))
    }

    /// Whatever else had the key loses it, and has the one it came with if that is free. An
    /// empty key is none, even where Bombers would give it one.
    pub fn give_key(&mut self, what: &Do, key: Option<&Key>) {
        self.forget_keys(|line, own| line == what || (own.is_some() && own == key));
        let key = key.map(ToString::to_string).unwrap_or_default();
        self.put_or_take(KEYS, &what.to_string(), Some(&Value::Word(key)));
    }

    pub fn first_key(&mut self, what: &Do) {
        let first = keys::first_of(what);
        self.forget_keys(|line, own| line == what || (own.is_some() && own == first.as_ref()));
    }

    pub fn first_keys(&mut self) {
        self.said.remove(KEYS);
    }

    // The file can be written by hand, so one thing can be in it more than once.
    fn forget_keys(&mut self, is: impl Fn(&Do, Option<&Key>) -> bool) {
        inner(&mut self.said, KEYS).retain(|line, key| {
            let key = key.as_str().and_then(|key| key.parse().ok());
            !Do::read(line).is_some_and(|line| is(&line, key.as_ref()))
        });
    }

    pub fn bar(&self) -> Vec<Do> {
        let own = self.said.get(BAR).and_then(Saved::as_array);
        match own {
            Some(own) => own
                .iter()
                .filter_map(|line| Do::read(line.as_str()?))
                .collect(),
            None => FIRST_BAR.iter().filter_map(|line| Do::read(line)).collect(),
        }
    }

    /// An empty one stays empty. None is as it came.
    pub fn keep_bar(&mut self, bar: Option<&[Do]>) {
        match bar {
            Some(bar) => {
                let bar: Vec<String> = bar.iter().map(ToString::to_string).collect();
                self.said.insert(BAR.into(), bar.into());
            }
            None => drop(self.said.remove(BAR)),
        }
    }

    pub fn is_on(&self, id: &str) -> bool {
        self.word(id) == ON
    }

    /// Of a setting in minutes.
    fn seconds(&self, id: &str) -> u64 {
        let minutes: f64 = self.word(id).parse().unwrap_or(1.0);
        (minutes * 60.0) as u64
    }

    pub fn lengths(&self) -> Lengths {
        Lengths {
            focus: self.seconds(FOCUS),
            short: self.seconds(BREAK),
            long: self.seconds(LONG_BREAK),
        }
    }

    pub fn turn_off(&mut self, id: &str) {
        self.put(None, id, &Value::Word(OFF.into()));
    }

    fn word(&self, id: &str) -> String {
        let setting = find(id);
        let fits = |value: &Value| setting.is_some_and(|setting| setting.fits(value));
        let said = self.said.get(id).and_then(read).filter(fits);
        let value = said.or_else(|| Some(setting?.start("")));
        value.map(|value| value.to_string()).unwrap_or_default()
    }

    fn table(&self, name: Option<&str>) -> Option<&Table> {
        match name {
            None => Some(&self.said),
            Some(name) => self.said.get(name)?.as_table(),
        }
    }

    fn words_in(&self, name: &str) -> impl Iterator<Item = (String, String)> {
        let said = self.table(Some(name)).into_iter().flatten();
        said.filter_map(|(id, word)| Some((id.clone(), word.as_str()?.to_owned())))
    }

    fn put(&mut self, table: Option<&str>, id: &str, value: &Value) {
        self.table_mut(table).insert(id.into(), written(value));
    }

    fn table_mut(&mut self, name: Option<&str>) -> &mut Table {
        match name {
            None => &mut self.said,
            Some(name) => inner(&mut self.said, name),
        }
    }

    fn put_or_take(&mut self, table: &str, id: &str, value: Option<&Value>) {
        let said = inner(&mut self.said, table);
        match value {
            Some(value) => said.insert(id.into(), written(value)),
            None => said.remove(id),
        };
    }
}

fn inner<'a>(said: &'a mut Table, name: &str) -> &'a mut Table {
    let table = said.entry(name).or_insert_with(|| Table::new().into());
    if !table.is_table() {
        *table = Table::new().into();
    }
    match table {
        Saved::Table(table) => table,
        _ => unreachable!("it was just made one"),
    }
}

fn read(saved: &Saved) -> Option<Value> {
    match saved {
        Saved::String(word) => Some(Value::Word(word.clone())),
        Saved::Float(number) => Some(Value::Number(*number)),
        Saved::Integer(number) => Some(Value::Number(*number as f64)),
        _ => None,
    }
}

fn written(value: &Value) -> Saved {
    match value {
        Value::Word(word) => word.as_str().into(),
        Value::Number(number) if number.fract() == 0.0 => (*number as i64).into(),
        Value::Number(number) => (*number).into(),
    }
}

fn aside(file: &Path) -> PathBuf {
    let named = |n: u32| file.with_file_name(format!("settings-unreadable-{n}.toml"));
    let mut n = 1;
    while named(n).exists() {
        n += 1;
    }
    named(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setting(id: &str) -> &'static Setting {
        find(id).unwrap()
    }

    fn choose(settings: &mut Settings, id: &str, typed: &str) {
        let setting = setting(id);
        settings.choose(setting, &setting.value(typed));
    }

    fn chosen(settings: &Settings) -> Chosen {
        let (themes, troubles) = themes::all(Path::new("no such folder"));
        settings.chosen(&themes, &troubles)
    }

    #[test]
    fn everything_starts_as_something_it_can_be() {
        for setting in ALL {
            for material in materials() {
                assert!(setting.fits(&setting.start(material)), "{}", setting.id);
            }
        }
    }

    #[test]
    fn a_key_written_twice_by_hand_is_moved_whole() {
        let folder = tempfile::tempdir().unwrap();
        let text = "[keys]\nclose = 'alt-9'\nundo = 'alt-9'\nHOME = 'alt-8'";
        std::fs::write(folder.path().join("settings.toml"), text).unwrap();
        let mut settings = Settings::open(folder.path()).unwrap();
        let what = |line: &str| Do::read(line).unwrap();
        settings.give_key(&what("home"), Some(&"alt-9".parse().unwrap()));
        let read = chosen(&settings);
        let key = |line: &str| read.key_of(&what(line)).map(ToString::to_string);
        assert_eq!(key("home").as_deref(), Some("alt-9"));
        assert_eq!(key("close").as_deref(), Some("alt-w"));
        assert_eq!(key("undo"), None);
        assert!(!read.keys.contains_key(&"alt-8".parse().unwrap()));
    }

    #[test]
    fn what_is_chosen_is_there_the_next_time() {
        let folder = tempfile::tempdir().unwrap();
        let mut settings = Settings::open(folder.path()).unwrap();
        choose(&mut settings, "theme", "nord");
        choose(&mut settings, "corners", "4.5");
        assert_eq!(chosen(&settings).word("screensaver-after"), Some(OFF));
        choose(&mut settings, "screensaver-after", "10");
        settings.choose_for(THEME, "weather", Some(&Value::Word("white".into())));
        settings.choose_for(VOLUME, "town", Some(&Value::Number(20.0)));
        settings.choose_for(MUTE, "town", Some(&Value::Word(ON.into())));
        settings.save().unwrap();

        let again = chosen(&Settings::open(folder.path()).unwrap());
        assert_eq!(again, chosen(&settings));
        assert_eq!(again.word("theme"), Some("nord"));
        assert_eq!(again.number("corners"), Some(4.5));
        assert_eq!(again.word("screensaver-after"), Some("10"));
        assert_eq!(again.themes["weather"], "white");
        let again_settings = Settings::open(folder.path()).unwrap();
        assert_eq!(again_settings.volume(Some("town")), 20.0);
        assert!(again_settings.is_muted(Some("town")) && !again_settings.is_muted(None));
        assert_eq!(again_settings.volume(Some("music")), 100.0);
        assert_eq!(again.troubles, [""; 0]);
    }

    #[test]
    fn each_material_remembers_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let mut settings = Settings::open(folder.path()).unwrap();
        choose(&mut settings, "corners", "6");
        choose(&mut settings, "items", "terminal");
        assert_eq!(chosen(&settings).number("corners"), Some(0.0));
        assert_eq!(chosen(&settings).word("font"), Some("mono"));

        choose(&mut settings, "corners", "3");
        choose(&mut settings, "items", "solid");
        assert_eq!(chosen(&settings).number("corners"), Some(6.0));
    }

    #[test]
    fn a_glass_theme_leaves_no_glass_behind() {
        let (themes, _) = themes::all(Path::new("no such folder"));
        let find = |id: &str| themes.iter().find(|theme| theme.id == id).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let mut settings = Settings::open(folder.path()).unwrap();
        choose(&mut settings, "frost", "30");
        let start = chosen(&settings);
        for (id, frost) in [("glass", 8.0), ("acrylic", 85.0)] {
            settings.wear(find(id));
            assert_eq!(chosen(&settings).word("items"), Some("glass"));
            assert_eq!(chosen(&settings).number("frost"), Some(frost));
        }
        choose(&mut settings, "glass", "40");
        settings.save().unwrap();
        let mut settings = Settings::open(folder.path()).unwrap();
        settings.wear(find("nord"));
        let mut now = chosen(&settings);
        now.values
            .insert("theme".into(), Value::Word(themes::FIRST.into()));
        assert_eq!(now, start);

        // Picked by hand, it stays.
        settings.wear(find("glass"));
        choose(&mut settings, "items", "glass");
        settings.wear(find("nord"));
        assert_eq!(chosen(&settings).word("items"), Some("glass"));
    }

    #[test]
    fn settings_that_cant_be_read_are_kept_aside() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.toml");
        for n in 1..=2 {
            std::fs::write(&file, "theme = nord").unwrap();
            let settings = Settings::open(folder.path()).unwrap();
            assert_eq!(chosen(&settings).troubles.len(), 1);
            settings.save().unwrap();
            let kept = folder.path().join(format!("settings-unreadable-{n}.toml"));
            assert_eq!(std::fs::read_to_string(kept).unwrap(), "theme = nord");
        }
    }

    #[test]
    fn one_wrong_setting_leaves_the_rest_and_what_it_doesnt_know() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.toml");
        let text = "theme = 'gone'\nbars = 'sideways'\nitems = 'terminal'\nlater = 'yes'";
        std::fs::write(&file, text).unwrap();
        let mut settings = Settings::open(folder.path()).unwrap();
        let read = chosen(&settings);
        assert_eq!(read.word("theme"), Some(themes::FIRST));
        assert_eq!(read.word("bars"), Some("inside"));
        assert_eq!(read.word("items"), Some("terminal"));
        assert_eq!(read.troubles.len(), 2);

        choose(&mut settings, "gaps", "12");
        settings.save().unwrap();
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(saved.contains("later") && saved.contains("gone"), "{saved}");
    }

    #[test]
    fn the_bar_is_as_it_came_until_it_is_changed_and_an_empty_one_stays_empty() {
        let folder = tempfile::tempdir().unwrap();
        let mut settings = Settings::open(folder.path()).unwrap();
        assert_eq!(settings.bar().len(), FIRST_BAR.len());
        let own = [Do::new("open").with("terminal"), Do::new("home")];
        settings.keep_bar(Some(&own));
        settings.save().unwrap();
        let mut settings = Settings::open(folder.path()).unwrap();
        assert_eq!(settings.bar(), own);
        settings.keep_bar(Some(&[]));
        assert!(settings.bar().is_empty());
        settings.keep_bar(None);
        assert_eq!(settings.bar().len(), FIRST_BAR.len());
    }
}
