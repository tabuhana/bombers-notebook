//! A key, written the way GPUI writes one: `alt-shift-left`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

const NAMED: [&str; 15] = [
    "space",
    "enter",
    "escape",
    "tab",
    "backspace",
    "delete",
    "insert",
    "home",
    "end",
    "pageup",
    "pagedown",
    "left",
    "right",
    "up",
    "down",
];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Key {
    ctrl: bool,
    alt: bool,
    shift: bool,
    key: String,
}

impl FromStr for Key {
    type Err = String;

    fn from_str(said: &str) -> Result<Self, String> {
        let lower = said.trim().to_lowercase();
        let mut rest = lower.as_str();
        let (mut ctrl, mut alt, mut shift) = (false, false, false);
        loop {
            let held = |name: &str| rest.strip_prefix(name)?.strip_prefix(['-', '+']);
            if let Some(after) = held("ctrl") {
                (ctrl, rest) = (true, after);
            } else if let Some(after) = held("alt") {
                (alt, rest) = (true, after);
            } else if let Some(after) = held("shift") {
                (shift, rest) = (true, after);
            } else {
                break;
            }
        }
        let key = match rest {
            "return" => "enter",
            "esc" => "escape",
            "del" => "delete",
            other => other,
        };
        let function = is_function(key);
        if !(key.chars().count() == 1 || function || NAMED.contains(&key)) {
            return Err(format!(
                "{said} isn't a key. One looks like alt-w or alt-shift-left"
            ));
        }
        let key = Self {
            ctrl,
            alt,
            shift,
            key: key.into(),
        };
        let shown = key.shown();
        if !(ctrl || alt || function) {
            return Err(format!(
                "{shown} is needed for typing. Put Alt or Ctrl in front of it"
            ));
        }
        if key.is_for_windows() {
            return Err(format!("{shown} belongs to Windows"));
        }
        if key.is_for_text() {
            return Err(format!("{shown} is needed for typing"));
        }
        Ok(key)
    }
}

fn is_function(key: &str) -> bool {
    let number = key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok());
    number.is_some_and(|n| (1..=24).contains(&n))
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let held = [
            (self.ctrl, "ctrl-"),
            (self.alt, "alt-"),
            (self.shift, "shift-"),
        ];
        for (held, name) in held {
            if held {
                f.write_str(name)?;
            }
        }
        f.write_str(&self.key)
    }
}

impl Key {
    fn is_for_windows(&self) -> bool {
        match self.key.as_str() {
            "tab" | "f4" => self.alt,
            "escape" => self.alt || self.ctrl,
            "space" => self.alt && !self.ctrl,
            "delete" => self.alt && self.ctrl,
            _ => false,
        }
    }

    // Copying, taking back, and getting around in what is typed.
    fn is_for_text(&self) -> bool {
        let keys = [
            "a",
            "c",
            "v",
            "x",
            "y",
            "z",
            "left",
            "right",
            "up",
            "down",
            "home",
            "end",
            "backspace",
            "delete",
            "insert",
        ];
        self.ctrl && !self.alt && keys.contains(&self.key.as_str())
    }

    /// For people to read: Alt+Shift+Left.
    pub fn shown(&self) -> String {
        let mut shown = String::new();
        for (held, name) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if held {
                shown += name;
            }
        }
        let mut letters = self.key.chars();
        shown.extend(letters.next().into_iter().flat_map(char::to_uppercase));
        shown + letters.as_str()
    }
}

impl TryFrom<String> for Key {
    type Error = String;

    fn try_from(said: String) -> Result<Self, String> {
        said.parse()
    }
}

impl From<Key> for String {
    fn from(key: Key) -> String {
        key.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_one_key_however_it_is_written() {
        for said in ["alt-shift-left", "Shift+Alt+Left", "ALT-SHIFT-LEFT"] {
            let key: Key = said.parse().unwrap();
            assert_eq!(key.to_string(), "alt-shift-left");
            assert_eq!(key.shown(), "Alt+Shift+Left");
        }
        let written = |said: &str| said.parse::<Key>().unwrap().to_string();
        assert_eq!(written("alt-return"), "alt-enter");
        assert_eq!(written("ctrl--"), "ctrl--");
        assert_eq!(written("f10"), "f10");
    }

    #[test]
    fn keys_that_would_get_in_the_way_are_refused() {
        let typing = [
            "w",
            "shift-w",
            "space",
            "enter",
            "ctrl-c",
            "ctrl-shift-left",
        ];
        let windows = [
            "alt-tab",
            "alt-f4",
            "alt-space",
            "ctrl-escape",
            "ctrl-alt-delete",
        ];
        let not_keys = ["alt-", "alt-weather", "f99", ""];
        for said in [&typing[..], &windows, &not_keys].concat() {
            assert!(said.parse::<Key>().is_err(), "{said}");
        }
        for said in [
            "ctrl-space",
            "ctrl-tab",
            "ctrl-k",
            "ctrl-alt-c",
            "alt-delete",
        ] {
            assert!(said.parse::<Key>().is_ok(), "{said}");
        }
        let why = "alt-space".parse::<Key>().unwrap_err();
        assert_eq!(why, "Alt+Space belongs to Windows");
    }
}
