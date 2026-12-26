//! The list of everything Bombers can do.

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thing {
    /// Also how it is typed.
    pub id: String,
    pub name: String,
    /// What else it can be found by.
    pub words: String,
    pub by: By,
    /// What it is, or what each of its choices is.
    #[serde(default)]
    pub sort: Sort,
    pub takes: Takes,
    /// What it can be done for one of, instead of for everything.
    #[serde(default)]
    pub of: Vec<Choice>,
}

/// Who does it. A look does its own things itself, without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum By {
    Bombers,
    Look,
}

/// For a menu, to put what belongs together under one name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sort {
    /// A pre-built app.
    Part,
    Game,
    /// An app, which is what Link makes.
    Added,
    #[default]
    Action,
    Setting,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Takes {
    Nothing,
    One(Vec<Choice>),
    Number {
        least: f64,
        most: f64,
    },
    /// One of the notebook, by its id. Which there are is in `See::Pages`.
    Page,
    /// On the web, as `address` makes it.
    Address,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub words: String,
    /// A file on this PC, for one that brings its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// An added app that can't be shown inside another window.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_window: bool,
}

impl Choice {
    pub fn new(id: &str, name: &str, words: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            words: words.into(),
            picture: None,
            own_window: false,
        }
    }
}

impl Thing {
    pub fn choices(&self) -> &[Choice] {
        match &self.takes {
            Takes::One(choices) => choices,
            _ => &[],
        }
    }
}

/// One thing to do, the way it is typed: `theme nord for weather`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Do {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_app: Option<String>,
}

impl Do {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.into(),
            with: None,
            for_app: None,
        }
    }

    pub fn with(self, with: &str) -> Self {
        Self {
            with: Some(with.into()),
            ..self
        }
    }

    pub fn for_app(self, app: &str) -> Self {
        Self {
            for_app: Some(app.into()),
            ..self
        }
    }

    /// None when nothing is typed.
    pub fn read(line: &str) -> Option<Self> {
        let mut words = line.split_whitespace();
        let id = words.next()?.to_lowercase();
        let words: Vec<&str> = words.collect();
        // Theirs mean something as they are.
        if [PAGE, WEB].contains(&id.as_str()) {
            let with = (!words.is_empty()).then(|| words.join(" "));
            return Some(Self {
                id,
                with,
                for_app: None,
            });
        }
        let (with, app) = match words.iter().position(|word| *word == "for") {
            Some(at) => (&words[..at], &words[at + 1..]),
            None => (&words[..], &[][..]),
        };
        let some = |words: &[&str]| (!words.is_empty()).then(|| typed(&words.join(" ")));
        Some(Self {
            id,
            with: some(with),
            for_app: some(app),
        })
    }
}

impl fmt::Display for Do {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.id)?;
        if let Some(with) = &self.with {
            write!(f, " {with}")?;
        }
        if let Some(app) = &self.for_app {
            write!(f, " for {app}")?;
        }
        Ok(())
    }
}

/// What is wrong with something to do, in plain words.
#[derive(Debug, Clone, PartialEq)]
pub enum Wrong {
    /// It isn't on the list.
    Unknown(String),
    /// It is, but it has to be told more.
    Unfinished(String),
    /// What it was told isn't one of its choices.
    NoChoice(String),
    Other(String),
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (Self::Unknown(why) | Self::Unfinished(why) | Self::NoChoice(why) | Self::Other(why)) =
            self;
        f.write_str(why)
    }
}

/// Opens a pre-built app.
pub const OPEN: &str = "open";
/// Opens a page of the notebook.
pub const PAGE: &str = "page";
/// Opens an address in the user's own browser.
pub const WEB: &str = "web";
/// Makes a pre-built app the same as everything else again.
pub const SAME: &str = "same";

impl Do {
    /// The same, with what was typed by its name turned into its id.
    pub fn named(self, list: &[Thing]) -> Self {
        let thing = list.iter().find(|known| known.id == self.id);
        let (choices, of) = thing.map_or((&[][..], &[][..]), |thing| (thing.choices(), &thing.of));
        let named = |choices: &[Choice], said: String| {
            let is = |choice: &&Choice| choice.id == said;
            let by_id = choices.iter().find(is);
            let known = by_id.or_else(|| choices.iter().find(|choice| typed(&choice.name) == said));
            known.map_or(said.clone(), |choice| choice.id.clone())
        };
        let is_address = thing.is_some_and(|thing| thing.takes == Takes::Address);
        Self {
            with: self.with.map(|with| match is_address {
                true => address(&with).unwrap_or(with),
                false => named(choices, with),
            }),
            for_app: self.for_app.map(|one| named(of, one)),
            id: self.id,
        }
    }

    /// For people to read: Theme Nord for Weather.
    pub fn shown(&self, list: &[Thing]) -> String {
        let thing = list.iter().find(|known| known.id == self.id);
        let (choices, of) = thing.map_or((&[][..], &[][..]), |thing| (thing.choices(), &thing.of));
        let name = |choices: &[Choice], id: &str| {
            let known = choices.iter().find(|choice| choice.id == id);
            known.map_or(id, |choice| &choice.name).to_owned()
        };
        let mut shown = thing.map_or(&self.id, |thing| &thing.name).clone();
        if let Some(with) = &self.with {
            shown = format!("{shown} {}", name(choices, with));
        }
        if let Some(app) = &self.for_app {
            shown = format!("{shown} for {}", name(of, app));
        }
        shown
    }

    /// The thing it is on the list, if all of it can be done.
    pub fn check<'a>(&self, list: &'a [Thing]) -> Result<&'a Thing, Wrong> {
        let find = |id: &str| list.iter().find(|thing| thing.id == id);
        let thing =
            find(&self.id).ok_or_else(|| Wrong::Unknown(format!("There is no {}", self.id)))?;
        let name = &thing.name;
        if let Some(app) = &self.for_app {
            if thing.of.is_empty() {
                let why = format!("{name} is for everything, not only for {app}");
                return Err(Wrong::Other(why));
            }
            if !thing.of.iter().any(|known| known.id == *app) {
                return Err(Wrong::Other(format!("{name}: {app} isn't here")));
            }
            if self.with.as_deref() == Some(SAME) {
                return Ok(thing);
            }
        }
        match (&thing.takes, self.with.as_deref()) {
            (Takes::Nothing, None) => Ok(thing),
            (Takes::Nothing, Some(with)) => Err(Wrong::Other(format!(
                "{name} does one thing, so {with} means nothing to it"
            ))),
            (Takes::One(_) | Takes::Page | Takes::Address, None) => {
                Err(Wrong::Unfinished(format!("{name}: which one?")))
            }
            // Whether it is still there is known where the notes are.
            (Takes::Page, Some(_)) => Ok(thing),
            // Only as it is made, so that whoever opens it needs no second look.
            (Takes::Address, Some(with)) => match address(with).as_deref() == Some(with) {
                true => Ok(thing),
                false => Err(Wrong::Other(format!("{with} isn't a web address"))),
            },
            (Takes::One(choices), Some(with)) => match choices.iter().any(|known| known.id == with)
            {
                true => Ok(thing),
                false => Err(Wrong::NoChoice(format!("{name}: there is no {with}"))),
            },
            (Takes::Number { least, most }, None) => Err(Wrong::Unfinished(format!(
                "{name}: a number from {least} to {most}"
            ))),
            (Takes::Number { least, most }, Some(with)) => match with.parse::<f64>() {
                Ok(number) if (*least..=*most).contains(&number) => Ok(thing),
                _ => Err(Wrong::Other(format!("{name} goes from {least} to {most}"))),
            },
        }
    }
}

/// What was typed, as a web address and never anything else that Windows could open. None when it
/// isn't one.
pub fn address(said: &str) -> Option<String> {
    let said = said.trim();
    let is_odd = |c: char| c.is_whitespace() || c.is_control() || "\\\"<>".contains(c);
    if said.contains(is_odd) {
        return None;
    }
    let is_scheme = |start: &str| start.chars().all(|c| c.is_ascii_alphanumeric());
    let whole = said.split_once("://").filter(|(start, _)| is_scheme(start));
    let is_here = said.starts_with("localhost");
    let (scheme, rest) = match whole {
        Some((scheme, rest)) => (scheme.to_lowercase(), rest),
        None => (if is_here { "http" } else { "https" }.into(), said),
    };
    if !["http", "https"].contains(&scheme.as_str()) {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (host, None),
    };
    let is_port = |port: &str| port.parse::<u16>().is_ok_and(|port| port > 0);
    let is_name = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_alphanumeric() || "-_".contains(c))
    };
    // A word alone is somebody's own only when they said so.
    let is_whole = whole.is_some() || host.contains('.') || host == "localhost";
    let is_one = is_whole && host.split('.').all(is_name) && port.is_none_or(is_port);
    is_one.then(|| format!("{scheme}://{rest}"))
}

/// "Tokyo Night" is typed `tokyo-night`.
pub fn typed(name: &str) -> String {
    let words: Vec<String> = name.split_whitespace().map(str::to_lowercase).collect();
    words.join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_read_and_written_the_same() {
        for line in ["home", "theme nord", "theme nord for weather", "corners 12"] {
            assert_eq!(Do::read(line).unwrap().to_string(), line);
        }
        assert_eq!(Do::read("  "), None);
    }

    #[test]
    fn a_web_address_is_one_and_nothing_else_that_opens() {
        for (said, made) in [
            ("example.com", "https://example.com"),
            (
                " HTTPS://Example.com/A?b=C#d ",
                "https://Example.com/A?b=C#d",
            ),
            ("http://nas:8080/", "http://nas:8080/"),
            ("localhost:3000", "http://localhost:3000"),
            (
                "example.com/?to=http://x.org",
                "https://example.com/?to=http://x.org",
            ),
            ("münchen.de", "https://münchen.de"),
        ] {
            assert_eq!(address(said).as_deref(), Some(made), "{said}");
            assert_eq!(address(made).as_deref(), Some(made), "{made}");
        }
        for not in [
            "",
            "word",
            "word?to=http://example.com",
            "two words.com",
            "https://",
            "https://.com",
            "file:///C:/Windows",
            "C:\\Windows\\notepad.exe",
            "javascript:alert(1)",
            "mailto:me@example.com",
            "https://bank.com@example.com",
            "example.com:port",
            "steam://run/1",
        ] {
            assert_eq!(address(not), None, "{not}");
        }
    }

    #[test]
    fn a_page_and_an_address_stay_as_they_are() {
        let thing = |id: &str, takes: Takes| Thing {
            id: id.into(),
            name: id.into(),
            words: String::new(),
            by: By::Look,
            sort: Sort::Action,
            takes,
            of: Vec::new(),
        };
        let list = [thing(PAGE, Takes::Page), thing(WEB, Takes::Address)];
        let line = "web https://example.com/For?Me";
        let read = Do::read(line).unwrap();
        assert_eq!(read.to_string(), line);
        assert!(read.check(&list).is_ok());
        let short = Do::read("web example.com").unwrap();
        assert!(short.check(&list).is_err());
        assert!(short.named(&list).check(&list).is_ok());
        assert!(Do::read("page 1a2b").unwrap().check(&list).is_ok());
        for less in ["page", "web"] {
            let wrong = Do::read(less).unwrap().check(&list).unwrap_err();
            assert!(matches!(wrong, Wrong::Unfinished(_)));
        }
    }

    #[test]
    fn it_is_shown_by_its_names() {
        let list = [Thing {
            id: "theme".into(),
            name: "Theme".into(),
            words: String::new(),
            by: By::Bombers,
            sort: Sort::Action,
            takes: Takes::One(vec![Choice::new("nord", "Nord", "")]),
            of: vec![Choice::new("gifts", "Gift ideas", "")],
        }];
        let shown = |line: &str| Do::read(line).unwrap().shown(&list);
        assert_eq!(shown("theme"), "Theme");
        assert_eq!(shown("theme nord for gifts"), "Theme Nord for Gift ideas");
        assert_eq!(shown("theme gone"), "Theme gone");
        assert_eq!(shown("gone"), "gone");
    }

    #[test]
    fn a_name_can_be_typed_as_it_is_shown() {
        let read = Do::read("Theme Tokyo Night for Gift ideas").unwrap();
        let meant = Do::new("theme").with("tokyo-night").for_app("gift-ideas");
        assert_eq!(read, meant);
    }

    #[test]
    fn a_name_that_differs_from_its_id_finds_it() {
        let gifts = || Choice::new("gifts", "Gift ideas", "");
        let thing = |id: &str, choice: Choice| Thing {
            id: id.into(),
            name: id.into(),
            words: String::new(),
            by: By::Look,
            sort: Sort::Action,
            takes: Takes::One(vec![choice]),
            of: vec![gifts()],
        };
        let list = [
            thing(OPEN, gifts()),
            thing("theme", Choice::new("nord", "Nord", "")),
        ];
        let named = |line: &str| Do::read(line).unwrap().named(&list).to_string();
        assert_eq!(named("open Gift ideas"), "open gifts");
        assert_eq!(named("open gifts"), "open gifts");
        assert_eq!(named("theme nord for gift ideas"), "theme nord for gifts");
        assert_eq!(named("theme gone"), "theme gone");
    }

    #[test]
    fn only_what_can_be_done_passes() {
        let thing = |id: &str, takes: Takes, of: &[&str]| Thing {
            id: id.into(),
            name: id.into(),
            words: String::new(),
            by: By::Bombers,
            sort: Sort::Action,
            takes,
            of: of.iter().map(|id| Choice::new(id, id, "")).collect(),
        };
        let one = |id: &str| Takes::One(vec![Choice::new(id, id, "")]);
        let list = [
            thing("home", Takes::Nothing, &[]),
            thing("open", one("weather"), &[]),
            thing("theme", one("nord"), &["weather"]),
            thing(
                "corners",
                Takes::Number {
                    least: 0.0,
                    most: 20.0,
                },
                &[],
            ),
        ];
        let check = |line: &str| {
            Do::read(line)
                .unwrap()
                .check(&list)
                .map(|thing| thing.id.clone())
        };

        for line in [
            "home",
            "open weather",
            "theme nord for weather",
            "theme same for weather",
            "corners 1.5",
        ] {
            assert!(check(line).is_ok(), "{line}");
        }
        assert!(matches!(check("hom"), Err(Wrong::Unknown(_))));
        assert!(matches!(check("theme"), Err(Wrong::Unfinished(_))));
        assert!(matches!(check("corners"), Err(Wrong::Unfinished(_))));
        assert!(matches!(check("theme nrod"), Err(Wrong::NoChoice(_))));
        for line in [
            "home now",
            "theme same",
            "theme nord for wether",
            "corners 21",
            "corners nan",
            "corners 5 for weather",
        ] {
            assert!(check(line).is_err(), "{line}");
        }
    }
}
