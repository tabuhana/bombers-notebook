//! A newer Bombers and an older one, that meet in the same folder.

use std::path::Path;
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use std::time::Duration;

use shared::{Ask, Do, Heard, Home, Line, Look, SPEAKS, State, Talk, Tell, VERSION, take_over};
use tempfile::TempDir;
use tokio::runtime::Runtime;

const PROGRAM: &str = env!("CARGO_BIN_EXE_bombers");
const WAIT: Duration = Duration::from_secs(20);

fn folder() -> (TempDir, Home) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("settings.toml"), "background = 'off'").unwrap();
    let home = Home::new(folder.path().into()).unwrap();
    (folder, home)
}

fn runtime() -> Runtime {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    runtime.enable_all().build().unwrap()
}

/// What a version before 17 says and does, word for word.
fn old(home: &Home, quits: bool) -> JoinHandle<()> {
    let home = home.clone();
    let (on, is_on) = channel();
    let old = std::thread::spawn(move || {
        runtime().block_on(async {
            let claim = home.claim().unwrap().expect("nobody else has it");
            let door = shared::open(&home).unwrap();
            on.send(()).unwrap();
            let mut line = shared::accept(&door).await.unwrap();
            let hello: serde_json::Value = line.hears.next().await.unwrap().unwrap();
            assert!(hello["hello"]["speaks"].as_u64().unwrap() > 3);
            let why = "This and Bombers aren't the same version. Close both and start again";
            let refused = serde_json::json!({ "refused": why });
            line.tells.say(&refused).await.unwrap();
            let quit: serde_json::Value = line.hears.next().await.unwrap().unwrap();
            let asked = serde_json::json!({ "do": { "n": 1, "what": { "id": "quit" } } });
            assert_eq!(quit, asked);
            let done = serde_json::json!({ "done": { "n": 1, "trouble": null } });
            line.tells.say(&done).await.unwrap();
            if !quits {
                // Until the other one gives up.
                while let Ok(Some(_)) = line.hears.next::<serde_json::Value>().await {}
            }
            drop((line, door));
            drop(claim);
        });
    });
    is_on.recv().unwrap();
    old
}

fn opens(home: &Home) -> Result<(Line, State), String> {
    let opened = runtime().block_on(take_over(home, Path::new(PROGRAM)));
    opened.map_err(|why| format!("{why:#}"))
}

/// Says hello the way another version does, and hears the answer.
fn greets(home: &Home, speaks: u32, opens: Option<u32>) -> Tell {
    runtime().block_on(async {
        let mut line = Line::to(home).await.unwrap();
        let hello = Ask::Hello {
            speaks,
            look: None,
            opens,
        };
        line.tells.say(&hello).await.unwrap();
        line.hears.next().await.unwrap().unwrap()
    })
}

fn quits(home: &Home) {
    let (say, heard) = channel();
    let hears = move |it| drop(say.send(it));
    let talk = Talk::open(home.clone(), Path::new(PROGRAM), None, hears).unwrap();
    let what = Do::new("quit");
    talk.say(Ask::Do { n: 1, what });
    while !matches!(
        heard.recv_timeout(WAIT).unwrap(),
        Heard::Tell(Tell::Done { .. })
    ) {}
    is_gone(home);
}

fn is_gone(home: &Home) {
    let began = std::time::Instant::now();
    while home.claim().unwrap().is_none() {
        assert!(began.elapsed() < WAIT, "it is still on");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn one_from_before_17_makes_room() {
    let (_folder, home) = folder();
    let old = old(&home, true);
    assert_eq!(opens(&home).map(drop), Ok(()));
    old.join().unwrap();
    // The one that is on now is this one.
    assert!(matches!(
        greets(&home, SPEAKS, Some(VERSION)),
        Tell::State(_)
    ));
    quits(&home);
}

#[test]
fn one_that_doesnt_quit_stays_and_the_user_hears_what_to_do() {
    let (_folder, home) = folder();
    let old = old(&home, false);
    let why = opens(&home).map(drop).unwrap_err();
    assert!(
        why.starts_with("An older Bombers is still running."),
        "{why}"
    );
    assert!(why.ends_with("open this one again"), "{why}");
    old.join().unwrap();
}

#[test]
fn a_newer_one_closes_this_one_the_way_the_user_does() {
    let (_folder, home) = folder();
    let (say, heard) = channel();
    let hears = move |it| drop(say.send(it));
    let look = Some(Look::default());
    let window = Talk::open(home.clone(), Path::new(PROGRAM), look, hears).unwrap();
    let next = || match heard.recv_timeout(WAIT).unwrap() {
        Heard::Tell(tell) => tell,
        Heard::Lost(why) => panic!("{why}"),
    };
    assert!(matches!(next(), Tell::State(_)));
    // What was changed last is kept.
    let what = Do::read("theme nord").unwrap();
    window.say(Ask::Do { n: 1, what });
    while !matches!(next(), Tell::Done { .. }) {}

    assert_eq!(greets(&home, SPEAKS, Some(VERSION + 1)), Tell::Quit);
    while !matches!(next(), Tell::Quit) {}
    // It waits for its window.
    assert!(home.claim().unwrap().is_none());
    drop(window);
    is_gone(&home);
    let kept = std::fs::read_to_string(home.folder.join("settings.toml")).unwrap();
    assert!(kept.contains("nord"), "{kept}");
}

#[test]
fn nobody_else_makes_it_leave() {
    let (_folder, home) = folder();
    let (line, _) = opens(&home).unwrap();
    let newer = "A newer Bombers is already open";
    // Up to 16, and one that only has another number.
    for (speaks, opens) in [(3, None), (SPEAKS, Some(VERSION - 1))] {
        assert_eq!(greets(&home, speaks, opens), Tell::Refused(newer.into()));
    }
    let Tell::Refused(why) = greets(&home, SPEAKS + 1, None) else {
        panic!("a tool can't make it leave");
    };
    assert!(
        why.starts_with("An older Bombers is still running"),
        "{why}"
    );
    for opens in [None, Some(VERSION)] {
        assert!(matches!(greets(&home, SPEAKS, opens), Tell::State(_)));
    }
    drop(line);
    quits(&home);
}
