//! The lock, with the real program, and with Windows' own password store.

mod installed;

use shared::{Ask, EVERYTHING, GAMES, Lock, Locking, Press, Secret, Song, Sound, SoundKind, Tell};

use installed::{Pc, Tool, says};

const PIN: &str = "pin-73519";

fn asks(tool: &mut Tool, pin: Option<&str>, to: Locking) -> Option<String> {
    let pin = pin.map(Secret::new);
    let n = tool.say(|n| Ask::Lock { n, pin, to });
    tool.done(n).1
}

fn makes_pin(window: &mut Tool) {
    let first = Locking::NewPin(Secret::new(PIN));
    assert_eq!(asks(window, None, first), None);
}

fn these(ids: &[&str]) -> Locking {
    Locking::These(ids.iter().map(|id| (*id).to_owned()).collect())
}

fn open(id: &str) -> Locking {
    Locking::Open(id.into())
}

fn lock(tool: &Tool) -> &Lock {
    &tool.state.as_ref().unwrap().lock
}

fn hears_of_the_lock(tool: &mut Tool) {
    while !matches!(tool.next(), Tell::Lock(_)) {}
}

#[test]
fn a_locked_section_opens_with_the_pin_and_closes_with_the_window() {
    let pc = Pc::new();
    let (mut window, mut link) = (pc.window(), pc.link());
    assert_eq!(lock(&window), &Lock::default());
    says(window.does("lock").as_ref(), "Make a PIN first");

    makes_pin(&mut window);
    let why = asks(&mut window, Some(PIN), these(&["moods", "nothing-like-it"]));
    says(why.as_ref(), "no nothing-like-it");
    assert_eq!(
        asks(&mut window, Some(PIN), these(&["moods", "notebook"])),
        None
    );
    assert!(!lock(&window).shows("moods") && lock(&window).shows("weather"));
    assert_eq!(asks(&mut window, Some(PIN), open("moods")), None);
    assert!(lock(&window).shows("moods") && !lock(&window).shows("notebook"));

    // Everyone gets the same answer, and anyone may close it.
    while !lock(&link).shows("moods") || lock(&link).locked.is_empty() {
        link.next();
    }
    assert_eq!(link.does("lock"), None);
    assert!(!lock(&link).shows("moods"));
    assert_eq!(asks(&mut window, Some(PIN), open("moods")), None);

    while !lock(&link).shows("moods") {
        link.next();
    }
    let mut all = window.all.clone();
    drop(window);
    hears_of_the_lock(&mut link);
    assert!(!lock(&link).shows("moods"));

    all.push_str(&link.all);
    drop(link);
    pc.quit();
    let window = pc.window();
    assert!(!lock(&window).shows("moods") && lock(&window).shows("weather"));
    all.push_str(&window.all);
    for text in [all, pc.written()] {
        assert!(!text.contains(PIN) && !text.contains("argon2"));
    }
}

#[test]
fn only_the_users_own_window_can_use_the_pin() {
    let pc = Pc::new();
    let mut window = pc.window();
    makes_pin(&mut window);
    assert_eq!(asks(&mut window, Some(PIN), these(&["moods"])), None);
    for name in ["program/bombers-link.exe", "elsewhere/happy-mask.exe"] {
        let mut other = pc.runs(name);
        let new = || Secret::new("another-pin");
        for to in [
            Locking::NewPin(new()),
            Locking::Forgotten(new()),
            these(&[]),
            open("moods"),
            Locking::Off,
        ] {
            says(asks(&mut other, Some(PIN), to).as_ref(), "Only you");
        }
        says(other.does("lock-after off").as_ref(), "Only you");
        assert!(!lock(&other).shows("moods"));
    }
    assert_eq!(window.does("lock-after 5"), None);
    says(
        asks(&mut window, None, Locking::Off).as_ref(),
        "your PIN first",
    );
    let why = asks(&mut window, Some("wrong"), Locking::Off);
    says(why.as_ref(), "isn't your PIN");
    let waits = asks(&mut window, Some(PIN), Locking::Off);
    says(waits.as_ref(), "Try again in 1 second");
    assert!(lock(&window).next_try.is_some());
    assert!(!lock(&window).shows("moods"));
}

#[test]
fn nothing_gets_past_the_lock_of_all_of_bombers() {
    let pc = Pc::new();
    let mut window = pc.window();
    let music = Sound {
        id: "music".into(),
        name: "A private game".into(),
        kind: SoundKind::Music,
        section: Some(GAMES.into()),
        is_playing: true,
        has_music: false,
        song: Some(Song {
            title: "a private song".into(),
            by: "somebody".into(),
        }),
        can: vec![Press::Play, Press::Pause],
    };
    window.say(|_| Ask::Sounds(vec![music]));
    assert_eq!(window.does("volume 40"), None);
    let song = |tool: &Tool| {
        let state = tool.state.as_ref().unwrap();
        let said = serde_json::to_string(state).unwrap();
        let shows = said.contains("a private song");
        assert_eq!(said.contains("A private game"), shows, "{said}");
        shows
    };
    assert!(song(&window));

    makes_pin(&mut window);
    assert_eq!(asks(&mut window, Some(PIN), these(&[EVERYTHING])), None);
    // What is told next to everyone comes after it.
    assert_eq!(window.does("volume 50"), None);
    assert!(!lock(&window).shows("weather") && !song(&window));
    for line in ["theme nord", "open weather", "background on"] {
        says(window.does(line).as_ref(), "is locked");
    }
    says(window.gives_key("theme", "alt-9").as_ref(), "is locked");
    for line in ["mute on", "mute off", "lock"] {
        assert_eq!(window.does(line), None, "{line}");
    }
    let mut link = pc.link();
    says(link.does("theme nord").as_ref(), "is locked");
    assert!(!song(&link));

    assert_eq!(asks(&mut window, Some(PIN), open(EVERYTHING)), None);
    assert_eq!(window.does("theme nord"), None);
    assert!(song(&window));

    // Locked by itself, what it is from hides it as well.
    assert_eq!(asks(&mut window, Some(PIN), these(&[GAMES])), None);
    assert_eq!(window.does("volume 60"), None);
    assert!(lock(&window).shows("weather") && !song(&window));
}
