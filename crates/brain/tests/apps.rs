//! The apps that were added with Link, with a pretend Link.

mod installed;

use shared::{Ask, Choice, Locking, Secret, Tell, Thing};

use installed::{Pc, Tool, says};

const PIN: &str = "pin-73519";

fn adds(pc: &Pc, ids: &[&str]) {
    let app = |id: &&str| {
        format!(
            r#"{{"id":"{id}","name":"{id} app","owner":"somebody","day":"2026-12-15","icon":null}}"#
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
fn one_that_is_locked_doesnt_open() {
    let pc = Pc::new();
    let mut window = pc.window();
    adds(&pc, &["a-board"]);
    has(&mut window, &["a-board"]);
    let these = Locking::These(["a-board".to_owned()].into());
    for to in [Locking::NewPin(Secret::new(PIN)), these] {
        let pin = Some(Secret::new(PIN));
        let n = window.say(|n| Ask::Lock { n, pin, to });
        assert_eq!(window.done(n).1, None);
    }
    says(window.does("start a-board").as_ref(), "locked");
    assert!(!pc.file("link/opened").exists());
}
