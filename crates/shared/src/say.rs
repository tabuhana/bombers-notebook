//! What is said over the line, one JSON message to a line.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Choice, Do, Key, Theme, Thing};

/// Goes up when a message changes in a way the other side can't read.
pub const SPEAKS: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ask {
    /// Always first. The answer is `State`, or `Refused`.
    Hello {
        speaks: u32,
        look: Option<Look>,
    },
    /// Answered with `Done` and the same number. So are the three below.
    Do {
        n: u64,
        what: Do,
    },
    /// Gives something a key, or takes its key away.
    Key {
        n: u64,
        what: Do,
        key: Option<Key>,
    },
    Bring {
        n: u64,
        bring: Bring,
    },
    /// Stops the brain.
    Off {
        n: u64,
    },
    /// A look's answer to a `Do` it was told.
    Done {
        n: u64,
        trouble: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tell {
    State(State),
    Refused(String),
    List(Vec<Thing>),
    Chosen(Chosen),
    Themes(Vec<Theme>),
    /// For a look: something of its own to do, which was typed somewhere else.
    Do {
        n: u64,
        what: Do,
    },
    Done {
        n: u64,
        trouble: Option<String>,
    },
}

/// Everything there is to know. Later only the part that changed is sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub list: Vec<Thing>,
    pub chosen: Chosen,
    pub themes: Vec<Theme>,
}

/// What a look can do of the list, with what it has to choose from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub can: BTreeMap<String, Vec<Choice>>,
}

/// What was chosen before Bombers kept it. Only what isn't chosen here yet is taken.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Bring {
    pub values: BTreeMap<String, Value>,
    /// What each material remembers for itself: `terminal`, then `corners`.
    #[serde(default)]
    pub made_of: BTreeMap<String, BTreeMap<String, Value>>,
    /// An app and its own theme.
    #[serde(default)]
    pub themes: BTreeMap<String, String>,
    /// What `items`, `glass` and `frost` were before the theme said what they are.
    #[serde(default)]
    pub before: Option<BTreeMap<String, Value>>,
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
