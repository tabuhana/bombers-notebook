//! What is said over the line, one JSON message to a line.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::parts::{Notice, Timing, Write};
use crate::see::{See, Seen, Town, Tune};
use crate::{
    Choice, Do, Key, Lock, Locking, Mixer, NewAi, Press, Question, Secret, Sound, Theme, Thing,
};

/// Goes up when a message changes in a way the other side can't read.
pub const SPEAKS: u32 = 7;
/// Of Bombers as a whole, with its window. Every one the user gets has the next number.
pub const VERSION: u32 = 22;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ask {
    /// Always first. The answer is `State`, or `Refused`. Whoever opens Bombers says which
    /// version it is, and an older one answers `Quit` and makes room.
    ///
    /// Two versions have only this in common, so none of it ever changes: `speaks`, `opens`,
    /// `Refused`, `Quit`, and what `Home` calls the lock and the line.
    Hello {
        speaks: u32,
        look: Option<Look>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opens: Option<u32>,
    },
    /// Answered with `Done` and the same number. So are the four below.
    Do { n: u64, what: Do },
    /// Gives something a key, or takes its key away. One that is taken is refused, unless it
    /// is taken `from` what the user agreed to.
    Key {
        n: u64,
        what: Do,
        key: Option<Key>,
        from: Option<Do>,
    },
    /// Puts the key of one thing back as it came.
    FirstKey { n: u64, what: Do, from: Option<Do> },
    /// Puts all of them back.
    FirstKeys { n: u64 },
    /// All that is in the bar at the bottom, from left to right. None is as it came.
    Bar { n: u64, bar: Option<Vec<Do>> },
    /// Brings the window to the front, or opens it.
    Show { n: u64 },
    /// Only from Bombers' own window. The user's PIN goes with it, except for the first one
    /// and for one they forgot.
    Lock {
        n: u64,
        pin: Option<Secret>,
        to: Locking,
    },
    /// Everything of the sender's that can be heard, in place of what it said before. Said
    /// again after every `State`. The answer is a `Mixer`, when something changed.
    Sounds(Vec<Sound>),
    /// All that the sender has on the screen of the music, the weather and this PC, in place of
    /// what it said before. Said again after every `State`. Each is answered with `Seen`, at
    /// once and whenever it changes. Nothing is read that nobody looks at.
    Sees(Vec<See>),
    /// Answered with `Done`, after everyone who sees it has been told.
    Tune { n: u64, to: Tune },
    /// Something in the user's notes. What is new gets its ids in `Wrote`, and then comes `Done`.
    Write { n: u64, all: Vec<Write> },
    /// Takes the last change of the notes back, or does it again.
    TakeBack { n: u64, again: bool },
    /// What a game had saved in the Bombers from before, by the name of its folder. For a game
    /// that opens and has saved nothing here yet.
    OldSaves { n: u64, game: String },
    /// Timers, and Pomodoro.
    Time { n: u64, to: Timing },
    /// Looks again which apps Link has added, for a menu that opens. A new `List` comes when they
    /// changed.
    Apps,
    /// Where the weather is for, among what `See::Towns` found.
    WeatherAt { n: u64, town: Town },
    /// Only from Bombers' own window. `Done` comes once the AI has said which models it has.
    Connect { n: u64, ai: NewAi },
    /// Something for the person's AI. The answer comes in `Words`, and `Done` after the last.
    Question { n: u64, question: Question },
    /// The answer to that question isn't needed any more.
    Stop { n: u64 },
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
    Lock(Lock),
    Seen {
        see: See,
        seen: Box<Seen>,
    },
    /// For whoever has this sound.
    Press {
        id: String,
        press: Press,
    },
    /// The ids of what a `Write` made, in its order. None for a change that made nothing.
    Wrote {
        n: u64,
        ids: Vec<Option<String>>,
    },
    /// The files the game had there, by their names without the ending. It isn't told when there
    /// are none.
    OldSaves {
        n: u64,
        saves: BTreeMap<String, serde_json::Value>,
    },
    /// A reminder, or a timer that ended. Bombers rings itself, and this is to show it.
    Notice(Notice),
    /// The next piece of an AI's answer.
    Words {
        n: u64,
        words: String,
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
    #[serde(default)]
    pub lock: Lock,
}

/// What a look can do of the list, with what it has to choose from. With `start` in it, the added
/// apps open in the look, and what there is to choose stays Bombers' own. One with an `own_window`
/// opens outside it all the same.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub can: BTreeMap<String, Vec<Choice>>,
    /// The games that ask for their `OldSaves`, by the names of their folders. Only of these is it
    /// said that what they had saved came over.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub games: BTreeSet<String>,
}

/// What a setting is while it is as Windows has it.
pub const WINDOWS: &str = "windows";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Chosen {
    /// Every setting, by its id in the list.
    pub values: BTreeMap<String, Value>,
    /// The pre-built apps that have a theme of their own.
    pub themes: BTreeMap<String, String>,
    /// What each key does.
    pub keys: BTreeMap<Key, Do>,
    /// What each key did when Bombers came.
    #[serde(default)]
    pub first_keys: BTreeMap<Key, Do>,
    /// What is in the bar at the bottom, from left to right. Something that is gone from the
    /// list stays in it, for when it is back.
    #[serde(default)]
    pub bar: Vec<Do>,
    /// What Windows has for each setting that is `windows` until the user picks something else,
    /// by its id. It changes as soon as it does there.
    #[serde(default)]
    pub windows: BTreeMap<String, String>,
    /// What couldn't be read, in plain words.
    pub troubles: Vec<String>,
}

impl Chosen {
    /// What a setting comes down to: when it is as Windows has it, that.
    pub fn is(&self, id: &str) -> Option<&str> {
        match self.values.get(id)? {
            Value::Word(word) if word == WINDOWS => Some(self.windows.get(id)?),
            Value::Word(word) => Some(word),
            Value::Number(_) => None,
        }
    }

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
    fn what_versions_have_in_common_never_changes() {
        let ask = |ask: Ask| serde_json::to_string(&ask).unwrap();
        let tell = |tell: Tell| serde_json::to_string(&tell).unwrap();
        let hello = |speaks, opens| Ask::Hello {
            speaks,
            look: None,
            opens,
        };
        let newest = r#"{"hello":{"speaks":4,"look":null,"opens":17}}"#;
        assert_eq!(ask(hello(4, Some(17))), newest);
        // Up to 16 nobody said which it is.
        let older: Ask = serde_json::from_str(r#"{"hello":{"speaks":3,"look":null}}"#).unwrap();
        assert_eq!(older, hello(3, None));
        let later = r#"{"hello":{"speaks":90,"look":null,"opens":99,"more":[1]}}"#;
        let later: Ask = serde_json::from_str(later).unwrap();
        assert_eq!(later, hello(90, Some(99)));
        let what = Do::new("quit");
        assert_eq!(
            ask(Ask::Do { n: 1, what }),
            r#"{"do":{"n":1,"what":{"id":"quit"}}}"#
        );
        assert_eq!(tell(Tell::Refused("No".into())), r#"{"refused":"No"}"#);
        assert_eq!(tell(Tell::Quit), r#""quit""#);
    }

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
        assert!(state.lock.shows("moods"));
    }
}
