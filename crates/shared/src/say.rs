//! What is said over the line, one JSON message to a line.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Choice, Do, Key, Mixer, Press, Sound, Theme, Thing};

/// Goes up when a message changes in a way the other side can't read.
pub const SPEAKS: u32 = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ask {
    /// Always first. The answer is `State`, or `Refused`.
    Hello { speaks: u32, look: Option<Look> },
    /// Answered with `Done` and the same number. So are the two below.
    Do { n: u64, what: Do },
    /// Gives something a key, or takes its key away.
    Key { n: u64, what: Do, key: Option<Key> },
    /// Brings the window to the front, or opens it.
    Show { n: u64 },
    /// Everything of the sender's that can be heard, in place of what it said before. Said
    /// again after every `State`. The answer is a `Mixer`, when something changed.
    Sounds(Vec<Sound>),
    /// A look's answer to a `Do` it was told.
    Done { n: u64, trouble: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tell {
    State(State),
    Refused(String),
    List(Vec<Thing>),
    Chosen(Chosen),
    Themes(Vec<Theme>),
    Mixer(Mixer),
    /// For whoever has this sound.
    Press {
        id: String,
        press: Press,
    },
    /// For a look: come to the front.
    Show,
    /// Bombers stops, and nobody starts it again. A look closes, and the brain waits for that.
    Quit,
    /// For a look: something of its own to do, which was asked somewhere else.
    Do {
        n: u64,
        what: Do,
    },
    Done {
        n: u64,
        trouble: Option<String>,
    },
}

/// Everything there is to know. Later only the part that changed is sent. A look can keep a
/// copy to open from, so what is new here has to have a default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub list: Vec<Thing>,
    pub chosen: Chosen,
    pub themes: Vec<Theme>,
    #[serde(default)]
    pub mixer: Mixer,
}

/// What a look can do of the list, with what it has to choose from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub can: BTreeMap<String, Vec<Choice>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Chosen {
    /// Every setting, by its id in the list.
    pub values: BTreeMap<String, Value>,
    /// The apps that have a theme of their own.
    pub themes: BTreeMap<String, String>,
    /// What each key does.
    pub keys: BTreeMap<Key, Do>,
    /// What couldn't be read, in plain words.
    pub troubles: Vec<String>,
}

impl Chosen {
    pub fn word(&self, id: &str) -> Option<&str> {
        match self.values.get(id)? {
            Value::Word(word) => Some(word),
            Value::Number(_) => None,
        }
    }

    pub fn number(&self, id: &str) -> Option<f64> {
        match self.values.get(id)? {
            Value::Number(number) => Some(*number),
            Value::Word(_) => None,
        }
    }

    pub fn key_of(&self, what: &Do) -> Option<&Key> {
        let mut keys = self.keys.iter();
        keys.find(|(_, does)| *does == what).map(|(key, _)| key)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Number(f64),
    Word(String),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::Number(number) => write!(f, "{number}"),
            Value::Word(word) => f.write_str(word),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_from_before_there_was_sound_is_still_read() {
        let copy = r#"{
            "list": [{
                "id": "home", "name": "Home", "words": "start", "by": "look",
                "takes": "nothing", "for_app": false
            }],
            "chosen": { "values": {}, "themes": {}, "keys": {}, "troubles": [] },
            "themes": []
        }"#;
        let state: State = serde_json::from_str(copy).unwrap();
        assert_eq!(state.list[0].id, "home");
        assert_eq!(state.mixer.plays_at("game"), 1.0);
    }
}
