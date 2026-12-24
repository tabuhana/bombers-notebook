//! The one list of everything Bombers can do.

use shared::{By, Choice, Look, OPEN, Takes, Theme, Thing};

use crate::settings::{self, Kind, Setting};

/// The built-in parts.
const PARTS: &[(&str, &str, &str)] = &[
    ("notebook", "Notebook", "notes write pages"),
    ("calendar", "Calendar", "events days month reminders"),
    ("weather", "Weather", "rain sun forecast temperature"),
    ("moods", "Moods", "feelings jars"),
    ("food", "Food", "meals eat health"),
    (
        "terminal",
        "Terminal",
        "shell command line prompt bash powershell",
    ),
];

/// What a look does, not the brain. The last says whether it has something to choose from.
const LOOKS: &[(&str, &str, &str, bool)] = &[
    ("home", "Home", "desktop board start", false),
    (OPEN, "Open", "app show part start", true),
    ("play", "Play", "game start", true),
    ("game", "Game", "back to leave enter playing", false),
    ("panes", "Panes", "windows open apps", false),
    ("close", "Close", "pane quit leave", false),
    ("split", "Split", "pane beside half new", false),
    ("expand", "Expand", "pane full big fill shrink", false),
    ("arrange", "Arrange", "home move edit done", false),
    ("widgets", "Widgets", "home add board", false),
    ("pictures", "Pictures", "home add photos images", false),
    ("wallpaper", "Wallpaper", "home background picture", false),
    ("undo", "Undo", "back mistake", false),
    ("redo", "Redo", "again forward", false),
    ("minimize", "Minimize", "window hide small", false),
    (
        "maximize",
        "Maximize",
        "window full screen big restore",
        false,
    ),
    (
        "close-window",
        "Close the window",
        "exit leave background",
        false,
    ),
];

pub const QUIT: &str = "quit";

/// For a look it is only what that look can do. With none open it is all there is.
pub fn list(themes: &[Theme], look: Option<&Look>) -> Vec<Thing> {
    let looks = LOOKS.iter().filter_map(|(id, name, words, chooses)| {
        let offers = look.map(|look| look.can.get(*id));
        // It is on the list unless this look can't do it.
        let offers = match offers {
            None => None,
            Some(offers) => Some(offers?),
        };
        Some(Thing {
            id: (*id).into(),
            name: (*name).into(),
            words: (*words).into(),
            by: By::Look,
            takes: match chooses {
                false => Takes::Nothing,
                true => Takes::One(choices(id, offers)),
            },
            for_app: false,
        })
    });
    let settings = settings::ALL.iter().map(|setting| thing(setting, themes));
    let quit = Thing {
        id: QUIT.into(),
        name: "Quit Bombers".into(),
        words: "exit stop off close everything background".into(),
        by: By::Bombers,
        takes: Takes::Nothing,
        for_app: false,
    };
    looks.chain(settings).chain([quit]).collect()
}

fn choices(id: &str, offers: Option<&Vec<Choice>>) -> Vec<Choice> {
    let parts = || {
        PARTS
            .iter()
            .map(|(id, name, words)| Choice::new(id, name, words))
    };
    let parts: Vec<Choice> = if id == OPEN {
        parts().collect()
    } else {
        Vec::new()
    };
    let Some(offers) = offers else {
        return parts;
    };
    // The brain knows its own parts best.
    let known = |offer: &Choice| parts.iter().find(|part| part.id == offer.id).cloned();
    let offers = offers.iter();
    offers
        .map(|offer| known(offer).unwrap_or_else(|| offer.clone()))
        .collect()
}

fn thing(setting: &Setting, themes: &[Theme]) -> Thing {
    let takes = match setting.kind {
        Kind::Number(least, most) => Takes::Number { least, most },
        Kind::One(choices) => {
            let choices = choices.iter();
            Takes::One(
                choices
                    .map(|(id, name, words)| Choice::new(id, name, words))
                    .collect(),
            )
        }
        Kind::Theme => {
            let words = |theme: &Theme| if theme.is_light { "light" } else { "dark" };
            let themes = themes.iter();
            Takes::One(
                themes
                    .map(|theme| Choice::new(&theme.id, &theme.name, words(theme)))
                    .collect(),
            )
        }
    };
    Thing {
        id: setting.id.into(),
        name: setting.name.into(),
        words: setting.words.into(),
        by: By::Bombers,
        takes,
        for_app: matches!(setting.kind, Kind::Theme),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    #[test]
    fn everything_is_typed_one_way_and_nothing_twice() {
        let (themes, _) = crate::themes::all(Path::new("no such folder"));
        let list = list(&themes, None);
        let ids: BTreeSet<_> = list.iter().map(|thing| &thing.id).collect();
        assert_eq!(ids.len(), list.len());
        for thing in &list {
            assert_eq!(thing.id, shared::typed(&thing.id));
            assert!(!thing.words.is_empty(), "{}", thing.id);
        }
    }

    #[test]
    fn a_look_has_only_what_it_can_do_and_what_it_brings() {
        let mut look = Look::default();
        let offers = vec![
            Choice::new("weather", "?", ""),
            Choice::new("gifts", "Gift ideas", ""),
        ];
        look.can.insert(OPEN.into(), offers);
        let list = list(&[], Some(&look));
        let ids: Vec<_> = list.iter().filter(|thing| thing.by == By::Look).collect();
        assert_eq!(ids.len(), 1);
        let names: Vec<_> = ids[0].choices().iter().map(|choice| &choice.name).collect();
        assert_eq!(names, ["Weather", "Gift ideas"]);
    }
}
