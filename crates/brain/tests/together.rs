//! The real program, a brain it started, and windows that aren't real.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::thread::sleep;
use std::time::{Duration, Instant};

use shared::parts::Timing;
use shared::{
    Ask, By, Choice, Do, Heard, Home, Key, Look, OPEN, Press, Sound, SoundKind, State, Takes, Talk,
    Tell, WEB,
};

mod folder;

use folder::Folder;

const PROGRAM: &str = env!("CARGO_BIN_EXE_bombers");
const WAIT: Duration = Duration::from_secs(10);

struct Pc(Folder);

impl Pc {
    fn new() -> Self {
        let pc = Self(Folder::new());
        // Otherwise each test has an icon by the clock.
        std::fs::write(pc.file("settings.toml"), "background = 'off'").unwrap();
        pc
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn home(&self) -> Home {
        Home::new(self.0.path().into()).unwrap()
    }

    fn talk(&self, look: Option<Look>) -> Side {
        let (say, heard) = channel();
        let tell = move |news| drop(say.send(news));
        let talk = Talk::open(self.home(), Path::new(PROGRAM), look, tell).unwrap();
        let mut side = Side {
            talk,
            heard,
            state: None,
            last: 0,
        };
        side.until("the state", |side| side.state.is_some());
        side
    }

    fn window(&self) -> Side {
        let mut look = Look::default();
        let opens = vec![
            Choice::new("weather", "Weather", ""),
            Choice::new("gifts", "Gift ideas", "presents"),
        ];
        look.can.insert(OPEN.into(), opens);
        look.can.insert("home".into(), Vec::new());
        look.can.insert("close-window".into(), Vec::new());
        self.talk(Some(look))
    }

    /// Something without a look, such as an AI.
    fn other(&self) -> Side {
        self.talk(None)
    }

    fn quit(&self) {
        assert_eq!(self.other().does("quit"), None);
        wait("the brain has gone", || {
            self.home().claim().unwrap().is_some()
        });
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        // It has the folder open.
        if !std::thread::panicking() {
            self.quit();
        }
    }
}

fn wait(what: &str, is: impl Fn() -> bool) {
    let began = Instant::now();
    while !is() {
        assert!(began.elapsed() < WAIT, "{what}");
        sleep(Duration::from_millis(20));
    }
}

struct Side {
    talk: Talk,
    heard: Receiver<Heard>,
    state: Option<State>,
    last: u64,
}

impl Side {
    fn next(&mut self) -> Tell {
        let tell = match self.heard.recv_timeout(WAIT).expect("something is said") {
            Heard::Tell(tell) => tell,
            Heard::Lost(why) => panic!("{why}"),
        };
        let state = self.state.as_mut();
        match (&tell, state) {
            (Tell::State(new), _) => self.state = Some(new.clone()),
            (Tell::Chosen(chosen), Some(state)) => state.chosen = chosen.clone(),
            (Tell::List(list), Some(state)) => state.list = list.clone(),
            (Tell::Themes(themes), Some(state)) => state.themes = themes.clone(),
            (Tell::Mixer(mixer), Some(state)) => state.mixer = mixer.clone(),
            _ => {}
        }
        tell
    }

    fn until(&mut self, what: &str, is: impl Fn(&Self) -> bool) {
        let began = Instant::now();
        while !is(self) {
            assert!(began.elapsed() < WAIT, "{what}");
            self.next();
        }
    }

    fn state(&self) -> &State {
        self.state.as_ref().unwrap()
    }

    fn word(&self, id: &str) -> &str {
        self.state().chosen.word(id).unwrap()
    }

    fn done(&mut self, wanted: u64) -> Option<String> {
        loop {
            if let Tell::Done { n, trouble } = self.next()
                && n == wanted
            {
                return trouble;
            }
        }
    }

    fn does(&mut self, line: &str) -> Option<String> {
        self.last += 1;
        let (n, what) = (self.last, Do::read(line).unwrap());
        self.talk.say(Ask::Do { n, what });
        self.done(n)
    }

    fn gives_key(&mut self, line: &str, key: &str) -> Option<String> {
        self.takes_key(line, key, None)
    }

    fn takes_key(&mut self, line: &str, key: &str, from: Option<&str>) -> Option<String> {
        self.last += 1;
        let (n, what) = (self.last, Do::read(line).unwrap());
        let key = Some(key.parse().unwrap());
        let from = from.and_then(Do::read);
        self.talk.say(Ask::Key { n, what, key, from });
        self.done(n)
    }

    fn puts_back(&mut self, line: &str, from: Option<&str>) -> Option<String> {
        self.last += 1;
        let (n, what) = (self.last, Do::read(line).unwrap());
        let from = from.and_then(Do::read);
        self.talk.say(Ask::FirstKey { n, what, from });
        self.done(n)
    }

    fn key_of(&self, line: &str) -> Option<String> {
        let key = self.state().chosen.key_of(&Do::read(line).unwrap());
        key.map(ToString::to_string)
    }

    fn plays(&self, id: &str, kind: SoundKind, is_playing: bool) {
        self.talk.say(Ask::Sounds(vec![Sound {
            id: id.into(),
            name: id.to_uppercase(),
            kind,
            is_playing,
            has_music: false,
            section: None,
            song: None,
            can: match kind {
                SoundKind::Music => vec![Press::Play, Press::Pause],
                _ => Vec::new(),
            },
        }]));
    }

    fn level(&self, id: &str) -> Option<f64> {
        Some(self.state().mixer.level(id)?.level)
    }

    fn has_theme(&self, id: &str) -> bool {
        self.state().themes.iter().any(|theme| theme.id == id)
    }
}

#[test]
fn what_one_chooses_shows_everywhere() {
    let pc = Pc::new();
    let (mut one, mut two, mut other) = (pc.window(), pc.window(), pc.other());

    assert_eq!(other.does("theme Tokyo Night"), None);
    one.until("its theme", |side| side.word("theme") == "tokyo-night");
    two.until("its theme", |side| side.word("theme") == "tokyo-night");

    assert_eq!(one.does("theme nord"), None);
    two.until("the window's theme", |side| side.word("theme") == "nord");
    other.until("the window's theme", |side| side.word("theme") == "nord");
}

#[test]
fn what_a_window_does_is_done_by_the_window() {
    let pc = Pc::new();
    let trouble = pc.other().does("home").unwrap();
    assert!(trouble.contains("isn't open"), "{trouble}");

    let mut window = pc.window();
    std::thread::scope(|scope| {
        let asked = scope.spawn(|| pc.other().does("open gift ideas"));
        let n = loop {
            if let Tell::Do { n, what } = window.next() {
                assert_eq!(what, Do::new("open").with("gifts"));
                break n;
            }
        };
        window.talk.say(Ask::Done { n, trouble: None });
        assert_eq!(asked.join().unwrap(), None);
    });
}

#[test]
fn locking_without_a_pin_opens_where_one_is_made() {
    let pc = Pc::new();
    let mut look = Look::default();
    look.can.insert("locks".into(), Vec::new());
    let mut window = pc.talk(Some(look));
    std::thread::scope(|scope| {
        let asked = scope.spawn(|| pc.other().does("lock"));
        let n = loop {
            if let Tell::Do { n, what } = window.next() {
                assert_eq!(what, Do::new("locks"));
                break n;
            }
        };
        window.talk.say(Ask::Done { n, trouble: None });
        assert_eq!(asked.join().unwrap(), None);
    });
}

#[test]
fn a_window_that_closes_halfway_leaves_nobody_waiting() {
    let pc = Pc::new();
    let mut window = pc.window();
    std::thread::scope(|scope| {
        let asked = scope.spawn(|| pc.other().does("home").unwrap());
        while !matches!(window.next(), Tell::Do { .. }) {}
        drop(window);
        assert!(asked.join().unwrap().contains("closed"));
    });
}

#[test]
fn everyone_knows_how_loud_everything_is() {
    let pc = Pc::new();
    let (mut music, mut town, mut other) = (pc.other(), pc.window(), pc.other());
    let trouble = other.does("play-pause").unwrap();
    assert!(trouble.contains("Nothing"), "{trouble}");

    music.plays("music", SoundKind::Music, true);
    town.plays("town", SoundKind::Town, true);
    let is_under = |side: &Side| side.level("town").is_some_and(|level| level < 0.5);
    town.until("the town is under the music", is_under);
    assert_eq!(town.level("music"), Some(1.0));

    // A level for one thing, by the name it is shown with, and one for everything.
    other.until("what can be heard", |side| side.level("town").is_some());
    assert_eq!(other.does("volume 50 for MUSIC"), None);
    music.until("its own level", |side| side.level("music") == Some(0.25));
    assert_eq!(other.does("mute on"), None);
    music.until("silence", |side| side.level("music") == Some(0.0));
    assert_eq!(other.does("mute off"), None);
    assert!(other.does("volume 50 for nothing").is_some());

    // The key goes to whoever plays, wherever it was pressed.
    assert_eq!(other.does("play-pause"), None);
    while !matches!(music.next(), Tell::Press { id, press: Press::Pause } if id == "music") {}

    // What is gone can't be heard, but its level is there when it is back.
    drop(music);
    town.until("the music has gone", |side| side.level("music").is_none());
    let mut music = pc.other();
    music.plays("music", SoundKind::Music, true);
    music.until("the same level", |side| side.level("music") == Some(0.25));
}

#[test]
fn speakers_are_chosen_and_the_usual_ones_come_back() {
    let pc = Pc::new();
    let mut other = pc.other();
    let speakers = other.state().list.iter();
    let mut speakers = speakers.filter(|thing| thing.id == "speakers");
    let Takes::One(speakers) = speakers.next().unwrap().takes.clone() else {
        panic!("there is something to choose from");
    };
    assert_eq!(speakers[0].id, "usual");
    // A PC can be without any.
    if let Some(one) = speakers.get(1) {
        assert_eq!(other.does(&format!("speakers {}", one.id)), None);
        other.until("the speakers", |side| {
            side.state().mixer.speakers.as_ref() == Some(&one.name)
        });
    }
    assert_eq!(other.does("speakers usual"), None);
    other.until("the usual ones", |side| {
        side.state().mixer.speakers.is_none()
    });
    assert!(other.does("speakers gone").is_some());
}

#[test]
fn it_is_still_there_after_the_brain_stopped() {
    let pc = Pc::new();
    let mut before = pc.other();
    for line in [
        "theme nord",
        "items terminal",
        "corners 3",
        "theme white for weather",
        "view 3d",
    ] {
        assert_eq!(before.does(line), None, "{line}");
    }
    assert_eq!(before.gives_key("open weather", "alt-e"), None);
    let chosen = before.state().chosen.clone();
    drop(before);
    pc.quit();

    let mut after = pc.other();
    assert_eq!(after.state().chosen, chosen);
    assert_eq!(after.word("theme"), "nord");
    assert_eq!(after.word("view"), "3d");
    assert_eq!(chosen.number("corners"), Some(3.0));
    assert_eq!(chosen.themes["weather"], "white");
    assert_eq!(after.key_of("open weather").unwrap(), "alt-e");
    assert_eq!(after.does("theme same for weather"), None);
    assert!(after.state().chosen.themes.is_empty());
}

#[test]
fn a_wrong_word_does_nothing_and_says_so() {
    let pc = Pc::new();
    let mut other = pc.other();
    assert_eq!(other.does("theme nord"), None);
    for (line, why) in [
        ("theme nrd", "nrd"),
        ("tokyo", "tokyo"),
        ("corners 99", "from 0 to 20"),
    ] {
        let trouble = other.does(line).unwrap();
        assert!(trouble.contains(why), "{line}: {trouble}");
    }
    assert!(other.gives_key("home", "alt-w").unwrap().contains("Close"));
    assert_eq!(other.word("theme"), "nord");
}

#[test]
fn a_window_is_given_every_key() {
    let changed = "bars = 'outside'\nitems = 'glass'\ntheme = 'jade-horse'\nview = '3d'\n\n\
                   [glass]\n\n[solid]\nfont = 'plain'\n";
    for chosen in ["", changed] {
        let pc = Pc::new();
        let settings = format!("background = 'off'\n{chosen}");
        std::fs::write(pc.file("settings.toml"), settings).unwrap();
        let window = pc.window();
        let keys = window.state().chosen.keys.iter();
        let mut keys: Vec<_> = keys.map(|(key, what)| format!("{key} {what}")).collect();
        keys.sort();
        let all = [
            "alt-a arrange",
            "alt-b wallpaper",
            "alt-c open calendar",
            "alt-enter open terminal",
            "alt-f expand",
            "alt-h home",
            "alt-k keys",
            "alt-l lock",
            "alt-m bottom-bar",
            "alt-n open notebook",
            "alt-s split",
            "alt-space apps",
            "alt-t theme",
            "alt-w close",
            "alt-z screensaver",
            "f10 game",
        ];
        assert_eq!(keys, all);
    }
}

#[test]
fn a_window_can_give_everything_a_key() {
    let pc = Pc::new();
    let mut look = Look::default();
    for thing in &pc.other().state().list {
        if thing.by == By::Look {
            let one = Choice::new("one", "One", "");
            look.can.insert(thing.id.clone(), vec![one]);
        }
    }
    let mut window = pc.talk(Some(look));
    let mut lines = Vec::new();
    for thing in window.state().list.clone() {
        // They need the real window: `only_the_users_own_window_can_use_the_pin`.
        if ["lock-after", WEB].contains(&thing.id.as_str()) {
            continue;
        }
        lines.push(thing.id.clone());
        let first = thing.choices().first();
        lines.extend(first.map(|choice| format!("{} {}", thing.id, choice.id)));
    }
    let held = ["alt-shift-", "ctrl-shift-", "ctrl-alt-", "ctrl-alt-shift-"];
    let keys = held
        .iter()
        .flat_map(|held| (1..=24).map(move |n| format!("{held}f{n}")));
    let keys: Vec<_> = keys.filter(|key| key.parse::<Key>().is_ok()).collect();
    assert!(keys.len() >= lines.len());
    let given: BTreeMap<_, _> = lines.iter().zip(&keys).collect();
    for (line, key) in &given {
        assert_eq!(window.gives_key(line, key), None, "{line}");
        assert_eq!(window.key_of(line).as_ref(), Some(*key), "{line}");
    }
    drop(window);
    pc.quit();
    let after = pc.other();
    for (line, key) in &given {
        assert_eq!(after.key_of(line).as_ref(), Some(*key), "{line}");
    }
}

#[test]
fn a_taken_key_moves_only_from_what_the_user_agreed_to() {
    let pc = Pc::new();
    let mut window = pc.other();
    let before = window.state().chosen.clone();
    for from in [None, Some("split")] {
        let why = window.takes_key("home", "alt-w", from).unwrap();
        assert_eq!(why, "Alt+W is already the key for Close");
        assert_eq!(window.state().chosen, before);
    }
    assert_eq!(window.takes_key("home", "alt-w", Some("close")), None);
    assert_eq!(window.key_of("home").unwrap(), "alt-w");
    assert_eq!(window.key_of("close"), None);
    drop(window);
    pc.quit();

    let mut after = pc.other();
    assert_eq!(after.key_of("home").unwrap(), "alt-w");
    assert_eq!(after.key_of("close"), None);
    // The other one has its own again as well.
    assert_eq!(after.puts_back("home", None), None);
    assert_eq!(after.state().chosen, before);
}

#[test]
fn keys_go_back_as_they_came() {
    let pc = Pc::new();
    let mut window = pc.other();
    let first = window.state().chosen.first_keys.clone();
    assert_eq!(window.state().chosen.keys, first);
    assert_eq!(window.gives_key("home", "alt-9"), None);
    assert_eq!(window.gives_key("theme nord", "alt-h"), None);
    // The key Home came with has gone to something else since.
    let why = window.puts_back("home", None).unwrap();
    assert_eq!(why, "Alt+H is already the key for Theme Nord");
    assert_eq!(window.puts_back("home", Some("theme nord")), None);
    assert_eq!(window.key_of("home").unwrap(), "alt-h");
    assert_eq!(window.key_of("theme nord"), None);

    assert_eq!(window.gives_key("theme nord", "alt-8"), None);
    assert_eq!(window.puts_back("theme nord", None), None);
    assert_eq!(window.state().chosen.keys, first);

    assert_eq!(window.does("corners 3"), None);
    for (line, key) in [("split", "alt-7"), ("theme white", "alt-s")] {
        assert_eq!(window.gives_key(line, key), None);
    }
    window.last += 1;
    let n = window.last;
    window.talk.say(Ask::Key {
        n,
        what: Do::new("undo"),
        key: None,
        from: None,
    });
    window.talk.say(Ask::FirstKeys { n: n + 1 });
    window.last += 1;
    assert_eq!(window.done(n + 1), None);
    assert_eq!(window.state().chosen.keys, first);
    assert_eq!(window.state().chosen.number("corners"), Some(3.0));
    let saved = std::fs::read_to_string(pc.file("settings.toml")).unwrap();
    assert!(!saved.contains("alt-"), "{saved}");
}

#[test]
fn a_theme_put_in_the_folder_shows_by_itself() {
    let pc = Pc::new();
    let mut window = pc.window();
    assert!(!window.has_theme("zebra"));
    let own = pc.file("themes").join("zebra");
    std::fs::create_dir_all(&own).unwrap();
    let colours = "background = '#101010'\nforeground = '#eeeeee'";
    std::fs::write(own.join("colors.toml"), colours).unwrap();
    window.until("the new theme", |side| side.has_theme("zebra"));
    assert_eq!(window.does("theme zebra"), None);
    let found = shared::find(&window.state().list, "zebra");
    assert_eq!(found[0].name(), "Zebra");
}

#[test]
fn a_glass_theme_goes_and_comes_through_the_real_thing() {
    let pc = Pc::new();
    let mut window = pc.window();
    window.does("theme glass");
    assert_eq!(window.word("items"), "glass");
    window.does("theme nord");
    assert_eq!(window.word("items"), "solid");
}

#[test]
fn a_slider_can_send_every_step() {
    let pc = Pc::new();
    let mut window = pc.window();
    for step in 0..=1000_u32 {
        let what = Do::new("corners").with(&format!("{}", f64::from(step) / 50.0));
        window.talk.say(Ask::Do {
            n: step.into(),
            what,
        });
    }
    assert_eq!(window.done(1000), None);
    assert_eq!(window.state().chosen.number("corners"), Some(20.0));
    assert_eq!(pc.other().state().chosen.number("corners"), Some(20.0));
}

#[test]
fn many_at_once_start_one_brain_and_all_are_heard() {
    let pc = Pc::new();
    std::thread::scope(|scope| {
        for n in 1..=8 {
            let pc = &pc;
            scope.spawn(move || {
                let trouble = pc
                    .other()
                    .gives_key(&format!("corners {n}"), &format!("alt-{n}"));
                assert_eq!(trouble, None);
            });
        }
    });
    let after = pc.other();
    for n in 1..=8 {
        assert_eq!(
            after.key_of(&format!("corners {n}")).unwrap(),
            format!("alt-{n}")
        );
    }
}

#[test]
fn quitting_waits_for_the_window_and_nobody_starts_it_again() {
    let pc = Pc::new();
    let (mut window, _stays) = (pc.window(), pc.other());
    assert_eq!(pc.other().does("quit"), None);
    while !matches!(window.next(), Tell::Quit) {}
    assert!(pc.home().claim().unwrap().is_none());
    drop(window);
    wait("the brain has gone", || {
        pc.home().claim().unwrap().is_some()
    });
    // Whoever lost it tries again after a second.
    sleep(Duration::from_millis(1500));
    assert!(pc.home().claim().unwrap().is_some());
}

// The program as it is installed, with a window that isn't real beside it.
fn installed(pc: &Pc) -> PathBuf {
    let folder = pc.file("program");
    std::fs::create_dir(&folder).unwrap();
    let program = folder.join("bombers.exe");
    std::fs::copy(PROGRAM, &program).unwrap();
    let window = Path::new(PROGRAM)
        .with_file_name("examples")
        .join("window.exe");
    std::fs::copy(window, folder.join("happy-mask.exe")).unwrap();
    program
}

fn opens(pc: &Pc, program: &Path, words: &[&str]) {
    let mut bombers = Command::new(program);
    let done = bombers
        .args(words)
        .env(shared::FOLDER, pc.0.path())
        .status();
    assert!(done.unwrap().success());
}

#[test]
fn opening_it_opens_the_window_and_the_second_time_brings_it_forward() {
    let pc = Pc::new();
    let program = installed(&pc);
    opens(&pc, &program, &[]);
    wait("the window", || pc.file("opened").exists());
    assert!(!pc.file("in front").exists());
    opens(&pc, &program, &[]);
    wait("the window in front", || pc.file("in front").exists());
}

#[test]
fn a_window_hears_what_came_over_and_only_of_the_games_it_has() {
    let pc = Pc::new();
    for game in ["pinball", "chess"] {
        let folder = pc.file("old/games").join(game);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("saved.json"), "{}").unwrap();
    }
    let program = installed(&pc);
    opens(&pc, &program, &[]);
    let card = || std::fs::read_to_string(pc.file("card")).unwrap_or_default();
    wait("the card", || !card().is_empty());
    let right = "Came over from the old Bombers: games' scores and matches (1)";
    assert_eq!(card(), right);
}

#[test]
fn with_windows_it_opens_the_window_only_when_it_cant_wait_by_the_clock() {
    let pc = Pc::new();
    let program = installed(&pc);
    opens(&pc, &program, &["startup"]);
    wait("the window", || pc.file("opened").exists());
}

#[test]
fn a_test_never_starts_with_windows() {
    let pc = Pc::new();
    let mut other = pc.other();
    assert!(other.does("startup on").is_some());
    assert_eq!(other.word("startup"), "off");
}

#[test]
fn it_leaves_when_nobody_needs_it_whatever_happens_in_the_themes_folder() {
    let pc = Pc::new();
    drop(pc.other());
    leaves(&pc, || {
        std::fs::write(pc.file("themes").join("note.txt"), "busy").unwrap();
    });
}

#[test]
fn a_window_that_stops_before_it_is_open_doesnt_keep_it_on() {
    let pc = Pc::new();
    let program = installed(&pc);
    std::fs::write(pc.file("stops"), "").unwrap();
    opens(&pc, &program, &[]);
    leaves(&pc, || {});
}

fn leaves(pc: &Pc, meanwhile: impl Fn()) {
    let began = Instant::now();
    while pc.home().claim().unwrap().is_none() {
        assert!(began.elapsed() < Duration::from_secs(15), "it is still on");
        meanwhile();
        sleep(Duration::from_millis(200));
    }
}

#[test]
fn a_timer_tells_the_window_when_it_is_over() {
    let pc = Pc::new();
    let mut window = pc.window();
    let to = Timing::Timer {
        name: "Tea".into(),
        seconds: 1,
    };
    window.talk.say(Ask::Time { n: 1, to });
    assert_eq!(window.done(1), None);
    loop {
        if let Tell::Notice(notice) = window.next() {
            assert_eq!(notice.text, "Tea is done");
            return;
        }
    }
}
