//! What the user has locked, and whether something may be shown.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{Secret, Sound};

/// All of Bombers, among what can be locked. The rest go by their id in `open`.
pub const EVERYTHING: &str = "everything";
/// All games together, with their menu.
pub const GAMES: &str = "games";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lock {
    /// There is a PIN.
    pub is_made: bool,
    pub locked: BTreeSet<String>,
    /// Which of those the PIN has opened since.
    pub open: BTreeSet<String>,
    /// After a wrong PIN: in milliseconds since 1970.
    pub next_try: Option<u64>,
}

impl Lock {
    /// Whether anything of this section may be shown, wherever that is.
    pub fn shows(&self, section: &str) -> bool {
        self.shows_anything() && !self.is_closed(section)
    }

    /// Whether anything of Bombers may be.
    pub fn shows_anything(&self) -> bool {
        !self.is_closed(EVERYTHING)
    }

    /// Whether its name and its song may be.
    pub fn shows_sound(&self, sound: &Sound) -> bool {
        let section = sound.section.as_deref();
        section.map_or_else(|| self.shows_anything(), |section| self.shows(section))
    }

    /// For a copy from before: what was open then isn't now.
    pub fn closed(self) -> Self {
        Self {
            open: BTreeSet::new(),
            ..self
        }
    }

    fn is_closed(&self, id: &str) -> bool {
        self.locked.contains(id) && !self.open.contains(id)
    }
}

/// What to do with the lock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Locking {
    /// The first one needs no other.
    NewPin(Secret),
    /// All that is locked from now on. What wasn't yet closes at once.
    These(BTreeSet<String>),
    /// This one, and no other.
    Open(String),
    /// A new PIN, once Windows knows that it is the user.
    Forgotten(Secret),
    /// No PIN, and nothing locked.
    Off,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ask;

    fn lock(locked: &[&str], open: &[&str]) -> Lock {
        let all = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
        Lock {
            is_made: true,
            locked: all(locked),
            open: all(open),
            next_try: None,
        }
    }

    #[test]
    fn what_is_locked_shows_only_once_it_is_opened() {
        assert!(Lock::default().shows("moods") && Lock::default().shows_anything());

        let some = lock(&["moods", "notebook"], &["moods"]);
        assert!(some.shows_anything() && some.shows("moods") && some.shows("weather"));
        assert!(!some.shows("notebook"));
        assert!(!some.closed().shows("moods"));

        let all = lock(&[EVERYTHING, "moods"], &["moods"]);
        for section in ["moods", "weather"] {
            assert!(!all.shows(section) && !all.shows_anything());
        }
        // Opening Bombers opens no section that is locked by itself.
        let inside = lock(&[EVERYTHING, "moods"], &[EVERYTHING]);
        assert!(inside.shows("weather") && !inside.shows("moods"));
    }

    #[test]
    fn a_pin_is_never_printed() {
        let secret = || Secret::new("not-to-be-seen");
        for to in [Locking::NewPin(secret()), Locking::Forgotten(secret())] {
            let ask = Ask::Lock {
                n: 1,
                pin: Some(secret()),
                to,
            };
            let printed = format!("{ask:?}");
            assert!(!printed.contains("not-to-be-seen"), "{printed}");
        }
    }
}
