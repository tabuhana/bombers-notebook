//! The search. Every word typed has to be found, but it can be the start of a word,
//! first letters, letters with others between them, or have a typo in it.

use crate::{Choice, Do, Thing};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found<'a> {
    pub thing: &'a Thing,
    pub choice: Option<&'a Choice>,
}

impl Found<'_> {
    pub fn name(&self) -> &str {
        self.choice.map_or(&self.thing.name, |choice| &choice.name)
    }

    pub fn does(&self) -> Do {
        let thing = Do::new(&self.thing.id);
        match self.choice {
            Some(choice) => thing.with(&choice.id),
            None => thing,
        }
    }
}

const WORDS_COUNT: f32 = 0.7;
const ABOVE_COUNTS: f32 = 0.6;

/// Best match first. With nothing typed it is the list itself, without the choices.
pub fn find<'a>(list: &'a [Thing], typed: &str) -> Vec<Found<'a>> {
    let typed = parts(typed);
    if typed.is_empty() {
        let all = list.iter();
        return all
            .map(|thing| Found {
                thing,
                choice: None,
            })
            .collect();
    }
    let mut found = Vec::new();
    for thing in list {
        let own = [
            (thing.name.as_str(), 1.0),
            (&thing.id, 1.0),
            (&thing.words, WORDS_COUNT),
        ];
        if let Some(score) = score(&typed, &own) {
            // Theme itself comes before a theme that is found just as well.
            found.push((
                score + 1.0,
                Found {
                    thing,
                    choice: None,
                },
            ));
        }
        for choice in thing.choices() {
            let texts = [
                (choice.name.as_str(), 1.0),
                (&choice.words, WORDS_COUNT),
                (&thing.name, ABOVE_COUNTS),
                (&thing.words, ABOVE_COUNTS * WORDS_COUNT),
            ];
            // Otherwise "theme" would bring every theme along.
            let itself =
                |word: &String| texts[..2].iter().any(|(text, _)| in_text(word, text) > 0.0);
            if !typed.iter().any(itself) {
                continue;
            }
            if let Some(score) = score(&typed, &texts) {
                let choice = Some(choice);
                found.push((score, Found { thing, choice }));
            }
        }
    }
    found.sort_by(|(a, _), (b, _)| b.total_cmp(a));
    found.into_iter().map(|(_, found)| found).collect()
}

fn parts(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect()
}

fn score(typed: &[String], texts: &[(&str, f32)]) -> Option<f32> {
    let mut sum = 0.0;
    for word in typed {
        let each = texts
            .iter()
            .map(|(text, counts)| in_text(word, text) * counts);
        let best = each.fold(0.0, f32::max);
        if best == 0.0 {
            return None;
        }
        sum += best;
    }
    let name = parts(texts[0].0).concat();
    let bonus = match name.strip_prefix(&typed.concat()) {
        Some("") => 50.0,
        Some(_) => 20.0,
        None => 0.0,
    };
    // Of two found equally well, the shorter name is nearer to what was typed.
    Some(sum / typed.len() as f32 + bonus - name.chars().count() as f32 * 0.05)
}

fn in_text(typed: &str, text: &str) -> f32 {
    let words = parts(text);
    let joined = words.concat();
    let each = words.iter().chain([&joined]);
    let best = each.map(|word| in_word(typed, word)).fold(0.0, f32::max);
    if best > 0.0 {
        best
    } else {
        scattered(typed, &words)
    }
}

fn in_word(typed: &str, word: &str) -> f32 {
    let (long, whole) = (typed.chars().count(), word.chars().count());
    if typed == word {
        100.0
    } else if word.starts_with(typed) {
        70.0 + 15.0 * long as f32 / whole as f32
    } else if long >= 2 && word.contains(typed) {
        50.0
    } else if has_typo(typed, word) {
        40.0
    } else {
        0.0
    }
}

fn has_typo(typed: &str, word: &str) -> bool {
    let typed: Vec<char> = typed.chars().collect();
    let word: Vec<char> = word.chars().collect();
    let allowed = match typed.len() {
        0..=3 => return false,
        4..=6 => 1,
        _ => 2,
    };
    // The word may not be typed to its end yet.
    let ends = typed.len() - allowed..=(typed.len() + allowed).min(word.len());
    ends.into_iter()
        .any(|end| changes(&typed, &word[..end]) <= allowed)
}

// How many letters are wrong, missing, extra, or swapped with the next.
fn changes(a: &[char], b: &[char]) -> usize {
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    rows[0] = (0..=b.len()).collect();
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let wrong = rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut least = wrong.min(rows[i - 1][j] + 1).min(rows[i][j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = least;
        }
    }
    rows[a.len()][b.len()]
}

// Letters in order with others between them, the first one at the start of a word.
fn scattered(typed: &str, words: &[String]) -> f32 {
    let typed: Vec<char> = typed.chars().collect();
    if typed.len() < 2 {
        return 0.0;
    }
    let starts = words.iter().map(|word| word.chars().next());
    let firsts: Vec<char> = starts.flatten().collect();
    if is_within(&typed, &firsts) {
        return 60.0;
    }
    let after = |start: usize| -> Vec<char> { words[start..].concat().chars().collect() };
    let found = (0..words.len())
        .filter(|start| firsts[*start] == typed[0])
        .any(|start| is_within(&typed, &after(start)));
    if found { 20.0 } else { 0.0 }
}

fn is_within(typed: &[char], letters: &[char]) -> bool {
    let mut rest = letters.iter();
    typed
        .iter()
        .all(|wanted| rest.any(|letter| letter == wanted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{By, Sort, Takes};

    fn thing(id: &str, name: &str, words: &str, choices: &[&str]) -> Thing {
        let choices = choices.iter();
        let choices: Vec<_> = choices
            .map(|name| Choice::new(&crate::typed(name), name, ""))
            .collect();
        Thing {
            id: id.into(),
            name: name.into(),
            words: words.into(),
            by: By::Bombers,
            sort: Sort::Action,
            takes: match choices.is_empty() {
                true => Takes::Nothing,
                false => Takes::One(choices),
            },
            of: Vec::new(),
        }
    }

    fn list() -> Vec<Thing> {
        let apps = ["Notebook", "Calendar", "Weather", "Moods"];
        let themes = [
            "Nord",
            "Tokyo Night",
            "Catppuccin Latte",
            "Catppuccin",
            "White",
        ];
        vec![
            thing("home", "Home", "desktop", &[]),
            thing("open", "Open", "app show", &apps),
            thing("theme", "Theme", "look colours", &themes),
            thing("corners", "Corners", "round square", &[]),
        ]
    }

    fn names(typed: &str) -> Vec<String> {
        let list = list();
        let found = find(&list, typed);
        found.iter().map(|found| found.name().to_owned()).collect()
    }

    #[test]
    fn nothing_typed_is_the_list_in_its_order() {
        assert_eq!(names(" "), ["Home", "Open", "Theme", "Corners"]);
    }

    #[test]
    fn it_is_found_however_it_is_typed() {
        for (typed, first) in [
            ("nord", "Nord"),
            ("NOR", "Nord"),
            ("tokyo", "Tokyo Night"),
            ("tokyonight", "Tokyo Night"),
            ("tokoy", "Tokyo Night"),
            ("tn", "Tokyo Night"),
            ("tkyngt", "Tokyo Night"),
            ("night theme", "Tokyo Night"),
            ("theme nord", "Nord"),
            ("wether", "Weather"),
            ("wthr", "Weather"),
            ("thmee", "Theme"),
            ("round", "Corners"),
            ("colours", "Theme"),
            ("catppuccin", "Catppuccin"),
            ("latte", "Catppuccin Latte"),
            ("cal", "Calendar"),
        ] {
            let found = names(typed);
            assert_eq!(found.first().map(String::as_str), Some(first), "{typed}");
        }
    }

    #[test]
    fn what_is_not_there_is_not_found() {
        for typed in ["zebra", "nord zebra", "qqq"] {
            assert_eq!(names(typed), [""; 0], "{typed}");
        }
    }

    #[test]
    fn the_name_of_a_thing_does_not_bring_all_its_choices() {
        assert_eq!(names("theme"), ["Theme"]);
    }

    #[test]
    fn a_choice_says_what_it_does() {
        let list = list();
        assert_eq!(find(&list, "nord")[0].does().to_string(), "theme nord");
    }
}
