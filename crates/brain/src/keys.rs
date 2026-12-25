//! Which key does what.

use std::collections::BTreeMap;

use shared::{Do, Key};

/// The ones Bombers comes with.
const FIRST: &[(&str, &str)] = &[
    ("alt-space", "apps"),
    ("alt-h", "home"),
    ("alt-w", "close"),
    ("alt-f", "expand"),
    ("alt-s", "split"),
    ("alt-a", "arrange"),
    ("alt-t", "theme"),
    ("alt-n", "open notebook"),
    ("alt-c", "open calendar"),
    ("alt-enter", "open terminal"),
    ("alt-m", "bottom-bar"),
    ("alt-k", "keys"),
    ("alt-z", "screensaver"),
    ("alt-b", "wallpaper"),
    ("alt-l", "lock"),
    ("f10", "game"),
];

pub fn first() -> BTreeMap<Key, Do> {
    let first = FIRST.iter();
    first
        .filter_map(|(key, line)| Some((key.parse().ok()?, Do::read(line)?)))
        .collect()
}

pub fn first_of(what: &Do) -> Option<Key> {
    let mut first = first().into_iter();
    first.find(|(_, does)| does == what).map(|(key, _)| key)
}

/// The user's own come first, and nothing else gets a key they gave away.
pub fn keys(
    own: impl Iterator<Item = (String, String)>,
    troubles: &mut Vec<String>,
) -> BTreeMap<Key, Do> {
    let mut keys = BTreeMap::new();
    let mut settled = Vec::new();
    for (line, key) in own {
        let Some(what) = Do::read(&line) else {
            continue;
        };
        if !key.is_empty() {
            match key.parse() {
                Ok(key) => drop(keys.insert(key, what.clone())),
                Err(why) => {
                    troubles.push(format!("the key for {what}: {why}"));
                    continue;
                }
            }
        }
        settled.push(what);
    }
    for (key, what) in first() {
        if !settled.contains(&what) {
            keys.entry(key).or_insert(what);
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(own: &[(&str, &str)]) -> (Vec<String>, Vec<String>) {
        let mut troubles = Vec::new();
        let own = own.iter();
        let own = own.map(|(line, key)| ((*line).to_owned(), (*key).to_owned()));
        let keys = keys(own, &mut troubles);
        let told = keys.iter().map(|(key, what)| format!("{key} {what}"));
        (told.collect(), troubles)
    }

    #[test]
    fn every_key_it_comes_with_is_one_and_is_there_once() {
        let (keys, troubles) = with(&[]);
        assert_eq!(keys.len(), FIRST.len());
        assert_eq!(first().len(), FIRST.len());
        assert_eq!(troubles, [""; 0]);
    }

    #[test]
    fn your_own_keys_win() {
        let own = [("home", "alt-w"), ("split", ""), ("theme nord", "f9")];
        let (keys, _) = with(&own);
        let has = |line: &str| keys.iter().any(|key| key == line);
        assert!(has("alt-w home") && has("f9 theme nord"));
        assert!(!has("alt-w close") && !has("alt-h home") && !has("alt-s split"));
    }

    #[test]
    fn a_key_that_isnt_one_is_told_of() {
        let (keys, troubles) = with(&[("home", "w")]);
        assert_eq!(troubles.len(), 1);
        assert!(keys.contains(&"alt-h home".to_owned()));
    }
}
