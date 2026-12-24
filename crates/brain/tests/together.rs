//! The real `bomb`, a brain it started, and windows that aren't real.

use std::path::Path;
use std::process::{Command, Output};
use std::sync::mpsc::{Receiver, channel};
use std::thread::sleep;
use std::time::{Duration, Instant};

use shared::{Ask, Bring, Choice, Do, Heard, Home, Look, OPEN, State, Talk, Tell, Value};
use tempfile::TempDir;

const PROGRAM: &str = env!("CARGO_BIN_EXE_bomb");
const WAIT: Duration = Duration::from_secs(10);

struct Pc(TempDir);

impl Pc {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn run(&self, line: &str) -> Output {
        let mut bomb = Command::new(PROGRAM);
        bomb.args(line.split_whitespace());
        bomb.env(shared::FOLDER, self.0.path()).output().unwrap()
    }

    fn says(&self, line: &str) -> String {
        let done = self.run(line);
        let error = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success() && error.is_empty(), "{line}: {error}");
        String::from_utf8(done.stdout).unwrap()
    }

    fn fails(&self, line: &str) -> String {
        let done = self.run(line);
        assert!(!done.status.success(), "{line}");
        String::from_utf8(done.stderr).unwrap()
    }

    fn window(&self) -> Window {
        let mut look = Look::default();
        let opens = vec![
            Choice::new("weather", "Weather", ""),
            Choice::new("gifts", "Gift ideas", "presents"),
        ];
        look.can.insert(OPEN.into(), opens);
        look.can.insert("home".into(), Vec::new());
        let home = Home::new(self.0.path().into()).unwrap();
        let (say, heard) = channel();
        let tell = move |news| drop(say.send(news));
        let talk = Talk::open(home, Path::new(PROGRAM), look, tell).unwrap();
        let mut window = Window {
            talk,
            heard,
            state: None,
        };
        window.until("the state", |window| window.state.is_some());
        window
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        // The brain has the folder open, and the last window may only just have gone.
        let began = Instant::now();
        while !self.run("off").status.success() && began.elapsed() < WAIT {
            sleep(Duration::from_millis(50));
        }
    }
}

struct Window {
    talk: Talk,
    heard: Receiver<Heard>,
    state: Option<State>,
}

impl Window {
    fn next(&mut self) -> Tell {
        let Heard::Tell(tell) = self.heard.recv_timeout(WAIT).expect("something is said") else {
            panic!("the brain stopped");
        };
        let state = self.state.as_mut();
        match (&tell, state) {
            (Tell::State(new), _) => self.state = Some(new.clone()),
            (Tell::Chosen(chosen), Some(state)) => state.chosen = chosen.clone(),
            (Tell::List(list), Some(state)) => state.list = list.clone(),
            (Tell::Themes(themes), Some(state)) => state.themes = themes.clone(),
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

    fn theme(&self) -> &str {
        let state = self.state.as_ref().unwrap();
        state.chosen.word("theme").unwrap()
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
}

#[test]
fn a_typed_theme_shows_in_every_window_and_a_picked_one_in_the_terminal() {
    let pc = Pc::new();
    let (mut one, mut two) = (pc.window(), pc.window());

    assert_eq!(pc.says("theme Tokyo Night"), "Theme: Tokyo Night\n");
    one.until("the typed theme", |window| window.theme() == "tokyo-night");
    two.until("the typed theme", |window| window.theme() == "tokyo-night");

    let what = Do::new("theme").with("nord");
    one.talk.say(Ask::Do { n: 7, what });
    assert_eq!(one.done(7), None);
    two.until("the picked theme", |window| window.theme() == "nord");
    assert!(pc.says("theme").contains("* nord"));
}

#[test]
fn what_a_window_does_is_done_by_the_window() {
    let pc = Pc::new();
    assert!(pc.fails("home").contains("isn't open"));

    let mut window = pc.window();
    std::thread::scope(|scope| {
        let typed = scope.spawn(|| pc.says("open gift ideas"));
        let n = loop {
            if let Tell::Do { n, what } = window.next() {
                assert_eq!(what, Do::new("open").with("gifts"));
                break n;
            }
        };
        window.talk.say(Ask::Done { n, trouble: None });
        typed.join().unwrap();
    });
}

#[test]
fn a_window_that_closes_halfway_leaves_nobody_waiting() {
    let pc = Pc::new();
    let mut window = pc.window();
    std::thread::scope(|scope| {
        let typed = scope.spawn(|| pc.fails("home"));
        while !matches!(window.next(), Tell::Do { .. }) {}
        drop(window);
        assert!(typed.join().unwrap().contains("closed"));
    });
}

#[test]
fn it_is_still_there_after_the_brain_stopped() {
    let pc = Pc::new();
    pc.says("theme nord");
    pc.says("items terminal");
    pc.says("corners 3");
    pc.says("theme white for weather");
    pc.says("key open weather alt-e");
    pc.says("off");

    assert!(pc.says("theme").contains("* nord"));
    assert!(pc.says("theme").contains("white for weather"));
    assert_eq!(pc.says("corners"), "Corners: 3, from 0 to 20\n");
    assert_eq!(pc.says("key open weather"), "open weather: Alt+E\n");
    pc.says("theme same for weather");
    assert!(!pc.says("theme").contains("for weather"));
}

#[test]
fn a_wrong_word_does_nothing_and_shows_the_closest() {
    let pc = Pc::new();
    pc.says("theme nord");
    assert!(pc.fails("theme nrd").contains("theme nord"));
    assert!(pc.fails("tokyo").contains("theme tokyo-night"));
    assert!(pc.fails("corners 99").contains("from 0 to 20"));
    assert!(pc.fails("key home alt-w").contains("close"));
    assert!(pc.fails("key home w").contains("typing"));
    assert!(pc.says("theme").contains("* nord"));
}

#[test]
fn a_theme_put_in_the_folder_is_there_at_once() {
    let pc = Pc::new();
    let mut window = pc.window();
    let own = pc.0.path().join("themes").join("mine");
    std::fs::create_dir_all(&own).unwrap();
    let colours = "background = '#101010'\nforeground = '#eeeeee'";
    std::fs::write(own.join("colors.toml"), colours).unwrap();

    pc.says("theme mine");
    window.until("the new theme", |window| window.theme() == "mine");
    let state = window.state.as_ref().unwrap();
    assert!(state.themes.iter().any(|theme| theme.id == "mine"));
}

#[test]
fn a_theme_put_in_the_folder_shows_in_the_window_by_itself() {
    let pc = Pc::new();
    let mut window = pc.window();
    let has = |window: &Window, id: &str| {
        let state = window.state.as_ref().unwrap();
        let on_the_list = shared::find(&state.list, id)
            .iter()
            .any(|found| found.name() == "Zebra");
        on_the_list && state.themes.iter().any(|theme| theme.id == id)
    };
    assert!(!has(&window, "zebra"));
    let own = pc.0.path().join("themes").join("zebra");
    std::fs::create_dir_all(&own).unwrap();
    let colours = "background = '#101010'\nforeground = '#eeeeee'";
    std::fs::write(own.join("colors.toml"), colours).unwrap();
    window.until("the new theme", |window| has(window, "zebra"));
}

#[test]
fn a_glass_theme_goes_and_comes_through_the_real_thing() {
    let pc = Pc::new();
    pc.says("theme glass");
    assert!(pc.says("items").contains("* glass"));
    pc.says("theme nord");
    assert!(pc.says("items").contains("* solid"));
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
    pc.says("bars outside");
    assert_eq!(pc.says("corners"), "Corners: 20, from 0 to 20\n");
}

#[test]
fn old_choices_are_brought_over_once() {
    let pc = Pc::new();
    let mut window = pc.window();
    let bring = Bring {
        values: [("theme".to_owned(), Value::Word("jade-horse".into()))].into(),
        ..Bring::default()
    };
    window.talk.say(Ask::Bring { n: 1, bring });
    assert_eq!(window.done(1), None);
    window.until("the old theme", |window| window.theme() == "jade-horse");
}

#[test]
fn many_at_once_start_one_brain_and_all_are_heard() {
    let pc = Pc::new();
    std::thread::scope(|scope| {
        for n in 1..=8 {
            let pc = &pc;
            scope.spawn(move || pc.says(&format!("key corners {n} alt-{n}")));
        }
    });
    for n in 1..=8 {
        let line = format!("corners {n}");
        assert_eq!(
            pc.says(&format!("key {line}")),
            format!("{line}: Alt+{n}\n")
        );
    }
}

#[test]
fn it_doesnt_stop_under_an_open_window() {
    let pc = Pc::new();
    let window = pc.window();
    assert!(pc.fails("off").contains("window is open"));
    drop(window);
}
