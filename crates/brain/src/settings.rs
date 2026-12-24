//! What the user has chosen. Only that is in the file; the rest starts as it says here.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Result;
use shared::{Bring, Chosen, Do, Key, Theme, Value};
use toml::{Table, Value as Saved};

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
    /// Its id, its name, and what else it can be found by.
    One(&'static [(&'static str, &'static str, &'static str)]),
    Number(f64, f64),
}

enum Starts {
    Word(&'static str),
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

const ITEMS: &str = "items";
const GLASS: &str = "glass";
const FROST: &str = "frost";
/// What items were before a theme said so, for when a theme that doesn't is chosen.
const BEFORE: &str = "before-theme";
const THEME: &str = "theme";
const APPS: &str = "app-themes";
const KEYS: &str = "keys";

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
];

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
            Starts::Words(each) => Value::Word(each.of(material).into()),
            Starts::Numbers(each) => Value::Number(each.of(material)),
            Starts::OfGlass(number) => Value::Number(*number),
        }
    }

    /// The material that remembers it, while items are made of `items`.
    fn material<'a>(&self, items: &'a str) -> Option<&'a str> {
        match self.starts {
            Starts::Word(_) => None,
            Starts::Numbers(_) | Starts::Words(_) => Some(items),
            Starts::OfGlass(_) => Some(GLASS),
        }
    }

    fn fits(&self, value: &Value) -> bool {
        match (&self.kind, value) {
            (Kind::Theme, Value::Word(_)) => true,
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
    let items = ALL.iter().find(|setting| setting.id == ITEMS);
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
        let own = self.words_in(APPS).filter(|(_, theme)| is_here(theme));
        let own = own.collect();
        let keys = keys::keys(self.words_in(KEYS), &mut troubles);
        Chosen {
            values,
            themes: own,
            keys,
            troubles,
        }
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

    /// No theme makes it the same as the rest.
    pub fn choose_for(&mut self, app: &str, theme: Option<&str>) {
        self.put_or_take(APPS, app, theme);
    }

    /// An empty key is none, even where Bombers would give it one.
    pub fn give_key(&mut self, what: &Do, key: Option<&Key>) {
        let key = key.map(ToString::to_string).unwrap_or_default();
        self.put_or_take(KEYS, &what.to_string(), Some(&key));
    }

    /// Takes what isn't chosen here yet, and says what it couldn't take.
    pub fn bring(&mut self, bring: &Bring) -> Vec<String> {
        let mut left = Vec::new();
        // These only make sense together: the material can be the theme's.
        let looks_chosen = [THEME, ITEMS].iter().any(|id| self.said.contains_key(*id));
        let is_look = |id: &str| id == THEME || MADE.iter().any(|(_, made)| *made == id);
        let everywhere = bring.values.iter().map(|(id, value)| (None, id, value));
        let by_material = bring.made_of.iter().flat_map(|(material, values)| {
            let values = values.iter();
            values.map(move |(id, value)| (Some(material.as_str()), id, value))
        });
        for (material, id, value) in everywhere.chain(by_material) {
            let setting = ALL.iter().find(|setting| {
                let fits = setting.id == id && setting.fits(value);
                fits && setting.material(material.unwrap_or_default()) == material
            });
            let material_is_known =
                material.is_none_or(|said| materials().any(|known| known == said));
            let Some(setting) = setting.filter(|_| material_is_known) else {
                left.push(format!("{id} {value}"));
                continue;
            };
            let is_chosen = self
                .table(material)
                .is_some_and(|said| said.contains_key(id));
            let is_chosen = is_chosen || (looks_chosen && is_look(id));
            if !is_chosen && setting.start(material.unwrap_or_default()) != *value {
                self.put(material, id, value);
            }
        }
        if let Some(before) = bring.before.as_ref().filter(|_| !looks_chosen) {
            let before = before.iter().filter(|(id, _)| is_look(id));
            let before = before.map(|(id, value)| (id.clone(), written(value)));
            let before: Table = before.collect();
            self.said.insert(BEFORE.into(), before.into());
        }
        for (app, theme) in &bring.themes {
            if !self.words_in(APPS).any(|(known, _)| known == *app) {
                self.choose_for(app, Some(theme));
            }
        }
        left
    }

    fn word(&self, id: &str) -> String {
        let setting = ALL.iter().find(|setting| setting.id == id);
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

    fn put_or_take(&mut self, table: &str, id: &str, word: Option<&str>) {
        let said = inner(&mut self.said, table);
        match word {
            Some(word) => said.insert(id.into(), word.into()),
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
        ALL.iter().find(|setting| setting.id == id).unwrap()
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
    fn what_is_chosen_is_there_the_next_time() {
        let folder = tempfile::tempdir().unwrap();
        let mut settings = Settings::open(folder.path()).unwrap();
        choose(&mut settings, "theme", "nord");
        choose(&mut settings, "corners", "4.5");
        settings.choose_for("weather", Some("white"));
        settings.save().unwrap();

        let again = chosen(&Settings::open(folder.path()).unwrap());
        assert_eq!(again, chosen(&settings));
        assert_eq!(again.word("theme"), Some("nord"));
        assert_eq!(again.number("corners"), Some(4.5));
        assert_eq!(again.themes["weather"], "white");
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
    fn what_a_theme_changed_is_brought_over_with_what_was_before() {
        let word = |word: &str| Value::Word(word.into());
        let bring = Bring {
            values: [
                ("theme".into(), word("acrylic")),
                ("items".into(), word("glass")),
            ]
            .into(),
            before: Some([("items".to_owned(), word("terminal"))].into()),
            ..Bring::default()
        };
        let (themes, _) = themes::all(Path::new("no such folder"));
        let nord = themes.iter().find(|theme| theme.id == "nord").unwrap();
        let folder = tempfile::tempdir().unwrap();
        let mut settings = Settings::open(folder.path()).unwrap();
        assert_eq!(settings.bring(&bring), [""; 0]);
        assert_eq!(chosen(&settings).word("items"), Some("glass"));
        settings.wear(nord);
        assert_eq!(chosen(&settings).word("items"), Some("terminal"));

        let mut settings = Settings::open(folder.path()).unwrap();
        settings.wear(nord);
        settings.bring(&bring);
        assert_eq!(chosen(&settings).word("theme"), Some("nord"));
        assert_eq!(chosen(&settings).word("items"), Some("solid"));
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
    fn what_comes_from_before_never_beats_what_is_chosen_here() {
        let folder = tempfile::tempdir().unwrap();
        let mut settings = Settings::open(folder.path()).unwrap();
        choose(&mut settings, "theme", "nord");
        let word = |word: &str| Value::Word(word.into());
        let values = [("theme", word("white")), ("bars", word("outside"))];
        let of_terminal = [
            ("corners", Value::Number(5.0)),
            ("glow", Value::Number(1.0)),
        ];
        let named = |values: Vec<(&str, Value)>| -> BTreeMap<String, Value> {
            let values = values.into_iter();
            values.map(|(id, value)| (id.to_owned(), value)).collect()
        };
        let left = settings.bring(&Bring {
            values: named(values.into()),
            made_of: [("terminal".to_owned(), named(of_terminal.into()))].into(),
            themes: [("weather".to_owned(), "jade-horse".to_owned())].into(),
            before: None,
        });

        assert_eq!(left, ["glow 1"]);
        choose(&mut settings, "items", "terminal");
        let now = chosen(&settings);
        assert_eq!(now.word("theme"), Some("nord"));
        assert_eq!(now.word("bars"), Some("outside"));
        assert_eq!(now.number("corners"), Some(5.0));
        assert_eq!(now.themes["weather"], "jade-horse");
    }
}
