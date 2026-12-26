//! The apps that were added with Link, with a pretend Link.

mod installed;

use shared::{Ask, Choice, Do, Locking, Look, Secret, Tell, Thing};

use installed::{Pc, Tool, says};

const PIN: &str = "pin-73519";

fn adds(pc: &Pc, ids: &[&str]) {
    let app = |id: &&str| {
        format!(
            r#"{{"id":"{id}","name":"{id} app","owner":"somebody","day":"2026-12-15","icon":null,"own_window":{}}}"#,
            id.ends_with("-fort")
        )
    };
    let apps: Vec<String> = ids.iter().map(app).collect();
    std::fs::create_dir_all(pc.file("link")).unwrap();
    std::fs::write(
        pc.file("link/apps.json"),
        format!(r#"{{"apps":[{}]}}"#, apps.join(",")),
    )
    .unwrap();
}

fn apps(tool: &Tool) -> Vec<String> {
    let list = &tool.state.as_ref().unwrap().list;
    let start = list.iter().find(|thing| thing.id == "start");
    let all = start.map_or(&[][..], Thing::choices).iter();
    all.map(|app: &Choice| app.id.clone()).collect()
}

/// The window as it is, with a place of its own for the added apps.
fn opens_apps() -> Look {
    let mut look = Look::default();
    look.can.insert("start".into(), Vec::new());
    look
}

fn has(tool: &mut Tool, ids: &[&str]) {
    tool.say(|_| Ask::Apps);
    while apps(tool) != ids {
        assert!(!matches!(tool.next(), Tell::Refused(_)));
    }
}

#[test]
fn an_added_app_is_on_the_list_and_says_when_it_is_open() {
    let pc = Pc::new();
    let mut window = pc.window();
    assert!(apps(&window).is_empty() && !window.has("start"));
    adds(&pc, &["a-board", "a-broken"]);
    has(&mut window, &["a-board", "a-broken"]);

    assert_eq!(window.does("start a-board app"), None);
    assert_eq!(
        std::fs::read_to_string(pc.file("link/opened")).unwrap(),
        "a-board"
    );
    says(
        window.does("start a-broken").as_ref(),
        "this PC doesn't have",
    );
    says(window.does("start gone").as_ref(), "no gone");

    adds(&pc, &["a-board"]);
    has(&mut window, &["a-board"]);
}

#[test]
fn one_with_its_own_window_never_opens_in_ours() {
    let pc = Pc::new();
    let mut window = pc.window_that(&opens_apps());
    adds(&pc, &["a-board", "a-fort"]);
    has(&mut window, &["a-board", "a-fort"]);
    let list = &window.state.as_ref().unwrap().list;
    let start = list.iter().find(|thing| thing.id == "start").unwrap();
    let own: Vec<_> = start.choices().iter().map(|app| app.own_window).collect();
    assert_eq!(own, [false, true]);

    // The window asks for it itself, and hears when it is open.
    assert_eq!(window.does("start a-fort"), None);
    let opened = || std::fs::read_to_string(pc.file("link/opened"));
    assert_eq!(opened().unwrap(), "a-fort");

    let what = Do::new("start").with("a-board");
    let asked = what.clone();
    window.say(|n| Ask::Do { n, what: asked });
    let passed = loop {
        if let Tell::Do { what, .. } = window.next() {
            break what;
        }
    };
    assert_eq!(passed, what);
    assert_eq!(opened().unwrap(), "a-fort");
}

#[test]
fn one_that_is_locked_doesnt_open() {
    let pc = Pc::new();
    let mut window = pc.window_that(&opens_apps());
    adds(&pc, &["a-board", "a-fort"]);
    has(&mut window, &["a-board", "a-fort"]);
    let these = Locking::These(["a-board".to_owned(), "a-fort".to_owned()].into());
    for to in [Locking::NewPin(Secret::new(PIN)), these] {
        let pin = Some(Secret::new(PIN));
        let n = window.say(|n| Ask::Lock { n, pin, to });
        assert_eq!(window.done(n).1, None);
    }
    for line in ["start a-board", "start a-fort"] {
        says(window.does(line).as_ref(), "locked");
    }
    assert!(!pc.file("link/opened").exists());
}
