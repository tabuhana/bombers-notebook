//! The one list of everything Bombers can do.

use shared::{By, Choice, Look, OPEN, PAGE, Sort, Takes, Theme, Thing, WEB};

use crate::settings::{self, Ai, Kind, Setting};

/// The pre-built apps.
const PARTS: &[(&str, &str, &str)] = &[
    ("notebook", "Notebook", "notes write pages"),
    ("calendar", "Calendar", "events days month year to-do tasks"),
    ("weather", "Weather", "rain sun forecast temperature"),
    ("moods", "Moods", "feelings jars"),
    ("habits", "Habits", "streak daily heat map track goals"),
    (
        "fitness",
        "Fitness",
        "food meals eat calories workouts exercise gym weight health",
    ),
    ("money", "Money", "finance bank book spending budgets bills"),
    (
        "clock",
        "Clock",
        "timers pomodoro focus reminders alarm world time",
    ),
    ("music", "Music", "player radio stations songs lofi"),
    (
        "monitor",
        "Monitor",
        "processor graphics card memory network heat cpu gpu btop",
    ),
    (
        "terminal",
        "Terminal",
        "shell command line prompt bash powershell",
    ),
];

#[derive(Clone, Copy)]
enum Asks {
    Nothing,
    Which,
    Page,
    Address,
}

/// What a look does, not the brain. The last is what it has to be told.
const LOOKS: &[(&str, &str, &str, Asks)] = &[
    ("home", "Home", "desktop board start", Asks::Nothing),
    (OPEN, "Open", "app pre-built show start", Asks::Which),
    (PLAY, "Play", "game start", Asks::Which),
    (PAGE, "Page", "notebook note open", Asks::Page),
    (
        WEB,
        "Web address",
        "website link internet browser url open",
        Asks::Address,
    ),
    (
        "game",
        "Games",
        "menu list back to leave enter playing",
        Asks::Nothing,
    ),
    (
        "apps",
        "Open",
        "apps pre-built programs games menu search everything",
        Asks::Nothing,
    ),
    ("panes", "Panes", "windows open apps", Asks::Nothing),
    ("close", "Close", "pane quit leave", Asks::Nothing),
    ("split", "Split", "pane beside half new", Asks::Nothing),
    (
        "expand",
        "Expand",
        "pane full big fill shrink",
        Asks::Nothing,
    ),
    ("arrange", "Arrange", "home move edit done", Asks::Nothing),
    ("widgets", "Widgets", "home add board", Asks::Nothing),
    (
        "pictures",
        "Pictures",
        "home add photos images",
        Asks::Nothing,
    ),
    (
        "wallpaper",
        "Wallpaper",
        "home background picture",
        Asks::Nothing,
    ),
    (
        "bottom-bar",
        "Bottom bar",
        "show hide dock row apps music",
        Asks::Nothing,
    ),
    (
        "keys",
        "Keys",
        "shortcuts binds hotkeys keyboard change help",
        Asks::Nothing,
    ),
    (
        "screensaver",
        "Screensaver",
        "ascii art relax idle watch",
        Asks::Nothing,
    ),
    (
        LOCKS,
        "What is locked",
        "pin password private hide sections notebook moods change",
        Asks::Nothing,
    ),
    ("undo", "Undo", "back mistake", Asks::Nothing),
    ("redo", "Redo", "again forward", Asks::Nothing),
    ("minimize", "Minimize", "window hide small", Asks::Nothing),
    (
        "maximize",
        "Maximize",
        "window full screen big restore",
        Asks::Nothing,
    ),
    (
        "close-window",
        "Close the window",
        "exit leave background",
        Asks::Nothing,
    ),
];

const PLAY: &str = "play";
pub const QUIT: &str = "quit";
pub const LOCK: &str = "lock";
/// Where the user makes a PIN and says what is locked.
pub const LOCKS: &str = "locks";
/// One key does both.
pub const PLAY_PAUSE: &str = "play-pause";
pub const NEXT: &str = "next";
pub const PREVIOUS: &str = "previous";
/// Opens an app that was added with Link.
pub const START: &str = "start";
/// Begins, pauses and goes on.
pub const FOCUS: &str = "focus";
/// In minutes.
pub const TIMER: &str = "timer";
pub const DISCONNECT: &str = "disconnect";

/// What the brain does itself that is no setting.
const OWN: &[(&str, &str, &str)] = &[
    (PLAY_PAUSE, "Play or pause", "music song stop sound media"),
    (NEXT, "Next song", "music skip track media"),
    (PREVIOUS, "Previous song", "music back track media"),
    (FOCUS, "Focus", "pomodoro work start pause timer clock"),
    (LOCK, "Lock", "close pin password private hide"),
    (
        QUIT,
        "Quit Bombers",
        "exit stop off close everything background",
    ),
];

/// What there is to choose from right now.
#[derive(Clone, Copy)]
pub struct Here<'a> {
    pub themes: &'a [Theme],
    pub speakers: &'a [Choice],
    /// What can be heard.
    pub sounds: &'a [Choice],
    /// What is connected. With none, nothing of it is on the list.
    pub ais: &'a [Ai],
    /// The apps that were added with Link. With none, there is nothing to start.
    pub apps: &'a [Choice],
}

/// For a look it is only what that look can do. With none open it is all there is.
pub fn list(here: Here, look: Option<&Look>) -> Vec<Thing> {
    let looks = LOOKS.iter().filter_map(|(id, name, words, asks)| {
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
            sort: match *id {
                OPEN => Sort::Part,
                PLAY => Sort::Game,
                _ => Sort::Action,
            },
            takes: match asks {
                Asks::Nothing => Takes::Nothing,
                Asks::Which => Takes::One(choices(id, offers)),
                Asks::Page => Takes::Page,
                Asks::Address => Takes::Address,
            },
            of: Vec::new(),
        })
    });
    let mut list: Vec<Thing> = looks.collect();
    let apps = list.iter().find(|thing| thing.id == OPEN);
    let apps = apps.map_or(&[][..], Thing::choices).to_vec();
    list.extend(
        settings::ALL
            .iter()
            .filter(|setting| !here.ais.is_empty() || !settings::needs_an_ai(setting.id))
            .map(|setting| thing(setting, here, &apps)),
    );
    if !here.ais.is_empty() {
        let ais = here.ais.iter();
        let ais = ais.map(|ai| Choice::new(&ai.id, &ai.name, &ai.address));
        list.push(Thing {
            id: DISCONNECT.into(),
            name: "Disconnect an AI".into(),
            words: "remove forget key sign out".into(),
            by: By::Bombers,
            sort: Sort::Action,
            takes: Takes::One(ais.collect()),
            of: Vec::new(),
        });
    }
    list.extend(OWN.iter().map(|(id, name, words)| Thing {
        id: (*id).into(),
        name: (*name).into(),
        words: (*words).into(),
        by: By::Bombers,
        sort: Sort::Action,
        takes: Takes::Nothing,
        of: Vec::new(),
    }));
    if !here.apps.is_empty() {
        list.push(Thing {
            id: START.into(),
            name: "Start".into(),
            words: "open added app link github program".into(),
            // A look can have a place for them. Without one they open in Link's own window.
            by: match look.is_some_and(|look| look.can.contains_key(START)) {
                true => By::Look,
                false => By::Bombers,
            },
            sort: Sort::Added,
            takes: Takes::One(here.apps.to_vec()),
            of: Vec::new(),
        });
    }
    list.push(Thing {
        id: TIMER.into(),
        name: "Timer".into(),
        words: "clock minutes countdown alarm egg".into(),
        by: By::Bombers,
        sort: Sort::Action,
        takes: Takes::Number {
            least: 1.0,
            most: 1440.0,
        },
        of: Vec::new(),
    });
    list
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
    // The brain knows the pre-built apps best.
    let known = |offer: &Choice| parts.iter().find(|part| part.id == offer.id).cloned();
    let offers = offers.iter();
    offers
        .map(|offer| known(offer).unwrap_or_else(|| offer.clone()))
        .collect()
}

fn thing(setting: &Setting, here: Here, apps: &[Choice]) -> Thing {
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
            let themes = here.themes.iter();
            Takes::One(
                themes
                    .map(|theme| Choice::new(&theme.id, &theme.name, words(theme)))
                    .collect(),
            )
        }
        Kind::Speakers => {
            let usual = Choice::new(settings::USUAL, "The usual ones", "windows default");
            Takes::One([&[usual], here.speakers].concat())
        }
        Kind::Ai => {
            let none = Choice::new(settings::NONE, "None", "off no");
            let ais = here.ais.iter().flat_map(|ai| {
                let named = |model: &String| {
                    Choice::new(&ai.with(model), &format!("{} {model}", ai.name), "model")
                };
                ai.models.iter().map(named)
            });
            Takes::One(std::iter::once(none).chain(ais).collect())
        }
    };
    Thing {
        id: setting.id.into(),
        name: setting.name.into(),
        words: setting.words.into(),
        by: By::Bombers,
        sort: Sort::Setting,
        takes,
        of: match setting.id {
            settings::THEME => apps.to_vec(),
            settings::VOLUME | settings::MUTE => here.sounds.to_vec(),
            _ => Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    fn here(themes: &[Theme]) -> Here<'_> {
        Here {
            themes,
            speakers: &[],
            sounds: &[],
            ais: &[],
            apps: &[],
        }
    }

    #[test]
    fn everything_is_typed_one_way_and_nothing_twice() {
        let (themes, _) = crate::themes::all(Path::new("no such folder"));
        let ai = Ai::new("My own", "http://localhost/v1".into(), vec!["one".into()]);
        let ais = &[ai];
        let here = Here {
            ais,
            apps: &[Choice::new("a-board", "Board", "")],
            ..here(&themes)
        };
        let list = list(here, None);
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
        let list = list(here(&[]), Some(&look));
        let ids: Vec<_> = list.iter().filter(|thing| thing.by == By::Look).collect();
        assert_eq!(ids.len(), 1);
        let names: Vec<_> = ids[0].choices().iter().map(|choice| &choice.name).collect();
        assert_eq!(names, ["Weather", "Gift ideas"]);
    }
}
