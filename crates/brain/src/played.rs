//! When each game was last played. A game says that it can be heard for as long as it is open, on
//! a console or not, so nothing else has to tell.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use jiff::Timestamp;
use shared::Home;
use shared::see::Played;

pub struct Games {
    file: PathBuf,
    last: BTreeMap<String, Timestamp>,
    open: BTreeSet<String>,
}

impl Games {
    pub fn new(home: &Home) -> Self {
        let file = home.folder.join("played.json");
        let last = std::fs::read(&file).ok();
        let last = last.and_then(|last| serde_json::from_slice(&last).ok());
        Self {
            file,
            last: last.unwrap_or_default(),
            open: BTreeSet::new(),
        }
    }

    /// All that are open now. Whether that changed anything.
    pub fn are_open(&mut self, open: BTreeSet<String>, now: Timestamp) -> bool {
        if open == self.open {
            return false;
        }
        // Both when it began and when it ended, since Bombers can stop in between.
        for id in open.symmetric_difference(&self.open) {
            self.last.insert(id.clone(), now);
        }
        self.open = open;
        if let Ok(last) = serde_json::to_vec(&self.last) {
            let new = self.file.with_extension("new");
            let _ = std::fs::write(&new, last).and_then(|()| std::fs::rename(&new, &self.file));
        }
        true
    }

    /// The last one first.
    pub fn seen(&self) -> Vec<Played> {
        let all = self.last.iter();
        let mut all: Vec<Played> = all
            .map(|(id, at)| Played {
                id: id.clone(),
                at: *at,
                is_open: self.open.contains(id),
            })
            .collect();
        all.sort_by_key(|one| std::cmp::Reverse(one.at));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_one_that_was_open_comes_first_also_after_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let home = Home::new(folder.path().into()).unwrap();
        let mut games = Games::new(&home);
        let at = |second| Timestamp::from_second(second).unwrap();
        let open = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
        assert!(games.are_open(open(&["console:tetris"]), at(1)));
        assert!(!games.are_open(open(&["console:tetris"]), at(2)));
        assert!(games.are_open(open(&["golf"]), at(3)));
        assert!(games.are_open(open(&["golf", "chess"]), at(4)));
        assert!(games.are_open(open(&["chess"]), at(5)));
        let seen = Games::new(&home).seen();
        let seen: Vec<_> = seen.iter().map(|one| (one.id.as_str(), one.at)).collect();
        assert_eq!(
            seen,
            [("golf", at(5)), ("chess", at(4)), ("console:tetris", at(3))]
        );
        assert!(games.seen()[1].is_open && !games.seen()[0].is_open);
    }
}
