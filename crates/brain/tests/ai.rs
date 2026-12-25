//! The real program, an AI that isn't one, and programs that stand in for Bombers' own.

mod installed;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bombers_brain::store::Store;
use shared::{Ask, Tell};

use installed::{KEY, Pc, SECRET_WORDS, Tool, WAIT, says};

/// What the pretend AI does with a question.
#[derive(Clone, Copy)]
enum Manner {
    Answers,
    /// Says one word, and then nothing for as long as it is listened to.
    Hangs,
}

struct PretendAi {
    address: String,
    heard: Arc<Mutex<Vec<String>>>,
}

impl PretendAi {
    fn new(manner: Manner) -> Self {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v1", door.local_addr().unwrap());
        let heard = Arc::new(Mutex::new(Vec::new()));
        let hears = heard.clone();
        std::thread::spawn(move || {
            for line in door.incoming() {
                let hears = hears.clone();
                std::thread::spawn(move || meet(line.unwrap(), manner, &hears));
            }
        });
        Self { address, heard }
    }

    fn heard(&self) -> Vec<String> {
        self.heard.lock().unwrap().clone()
    }

    fn questions(&self) -> usize {
        let heard = self.heard();
        heard.iter().filter(|it| it.starts_with("POST")).count()
    }
}

fn meet(mut line: TcpStream, manner: Manner, hears: &Mutex<Vec<String>>) {
    let Some(asked) = read(&line) else { return };
    hears.lock().unwrap().push(asked.clone());
    let mut say = |status: &str, more: &str, body: &str| {
        let head = format!("HTTP/1.1 {status}\r\nconnection: close\r\n{more}\r\n");
        let _ = line.write_all(format!("{head}{body}").as_bytes());
    };
    if asked.starts_with("GET /elsewhere") {
        return say("302 Found", "location: /v1/models\r\n", "");
    }
    if !asked.contains(&format!("Bearer {KEY}")) {
        // As some do, it repeats what it was given.
        let body = format!("{{\"error\":{{\"message\":\"wrong: {asked:?}\"}}}}");
        let status = if asked.contains("Bearer teapot") {
            "418 No"
        } else {
            "401 No"
        };
        let body = if status.starts_with("418") {
            r#"{"error":{"message":"teapot is no key"}}"#
        } else {
            &body
        };
        return say(status, "", body);
    }
    if asked.starts_with("GET /v1/models") {
        return say(
            "200 OK",
            "",
            r#"{"data":[{"id":"small"},{"id":"maker/Large"}]}"#,
        );
    }
    let word = |word: &str| {
        format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{word}\"}}}}]}}\n\n")
    };
    match manner {
        Manner::Answers => say(
            "200 OK",
            "",
            &[&word("Hello "), &word("there"), "data: [DONE]\n\n"]
                .map(|it| it.to_string())
                .concat(),
        ),
        Manner::Hangs => {
            say("200 OK", "", &word("Hello "));
            // Until the other side hangs up.
            let _ = line.read(&mut [0]);
            hears.lock().unwrap().push("hung up".into());
        }
    }
}

fn read(line: &TcpStream) -> Option<String> {
    let mut reader = BufReader::new(line);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if reader.read_line(&mut head).ok()? == 0 {
            return None;
        }
    }
    let length = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse().ok())?
    });
    let mut body = vec![0; length.unwrap_or(0)];
    reader.read_exact(&mut body).ok()?;
    Some(head + &String::from_utf8(body).unwrap())
}

#[test]
fn the_key_stays_in_the_locked_store_and_each_tool_has_its_own_switch() {
    let ai = PretendAi::new(Manner::Answers);
    let pc = Pc::new();
    let (mut window, mut link) = (pc.window(), pc.link());
    says(link.hears().1.as_ref(), "No AI");
    assert!(!window.has("ai"));

    assert_eq!(window.connects("Home", &ai.address, KEY), None);
    assert!(window.has("ai") && window.has("disconnect"));
    // Off is how both begin, and nothing gets as far as the AI.
    says(link.hears().1.as_ref(), "until you turn that on");
    says(window.hears().1.as_ref(), "until you turn that on");
    assert_eq!(window.does("ai-link on"), None);
    // It has two models, and which one is for the user to say.
    says(link.hears().1.as_ref(), "which AI answers");
    assert_eq!(ai.questions(), 0);

    assert_eq!(window.does("ai Home maker/Large"), None);
    assert_eq!(link.hears(), ("Hello there".into(), None));
    says(window.hears().1.as_ref(), "until you turn that on");
    assert_eq!(ai.questions(), 1);
    let question = ai.heard().pop().unwrap();
    for part in ["maker/Large", "Be kind", SECRET_WORDS] {
        assert!(question.contains(part), "{question}");
    }

    // It is all there the next time Bombers starts.
    let mut all = window.all.clone() + &link.all;
    drop((window, link));
    pc.quit();
    let mut link = pc.link();
    assert_eq!(link.hears(), ("Hello there".into(), None));
    all.push_str(&link.all);
    let written = pc.written();
    assert!(written.contains("[ais.home]"), "{written}");
    for text in [all, written] {
        assert!(!text.contains(KEY) && !text.contains(SECRET_WORDS));
    }

    let mut window = pc.window();
    assert_eq!(window.does("disconnect home"), None);
    assert!(!window.has("ai"));
    says(link.hears().1.as_ref(), "No AI");
    let left = Store::new(&pc.home()).key("home", &ai.address).unwrap();
    assert!(left.is_none());
}

#[test]
fn nobody_lets_themselves_in() {
    let ai = PretendAi::new(Manner::Answers);
    let pc = Pc::new();
    let mut window = pc.window();
    assert_eq!(window.connects("Home", &ai.address, KEY), None);
    assert_eq!(window.does("ai home/small"), None);
    for name in [
        "program/bombers-link.exe",
        "program/stranger.exe",
        "elsewhere/happy-mask.exe",
    ] {
        let mut other = pc.runs(name);
        for line in ["ai-link on", "ai-agent on", "ai none", "disconnect home"] {
            says(other.does(line).as_ref(), "Only you");
            says(other.gives_key(line, "alt-9").as_ref(), "Only you");
        }
        says(
            other.connects("Other", &ai.address, KEY).as_ref(),
            "Only you",
        );
    }
    for line in ["ai-link on", "ai-agent on"] {
        assert_eq!(window.does(line), None);
    }
    let all = [
        "ai home/small",
        "ai-link on",
        "ai-agent off",
        "disconnect home",
    ];
    for (n, line) in all.iter().enumerate() {
        assert_eq!(window.gives_key(line, &format!("alt-{n}")), None);
    }
    for name in ["program/stranger.exe", "elsewhere/happy-mask.exe"] {
        says(pc.runs(name).hears().1.as_ref(), "own programs");
    }
    assert_eq!(ai.questions(), 0);
    assert_eq!(window.hears(), ("Hello there".into(), None));
}

#[test]
fn a_key_goes_only_where_it_was_given_for() {
    let (ai, other) = (
        PretendAi::new(Manner::Answers),
        PretendAi::new(Manner::Answers),
    );
    let pc = Pc::new();
    let mut window = pc.window();
    let elsewhere = ai.address.replace("/v1", "/elsewhere");
    for (address, key, why) in [
        (ai.address.as_str(), "wrong", "doesn't accept"),
        (ai.address.as_str(), "", "needs a key"),
        (ai.address.as_str(), "teapot", "… is no key"),
        (elsewhere.as_str(), KEY, "another one"),
        ("http://ai.example/v1", KEY, "https"),
        ("http://127.0.0.1:9/v1", KEY, "can't be reached"),
    ] {
        says(window.connects("Wrong", address, key).as_ref(), why);
    }
    // What didn't work isn't kept.
    assert!(!window.has("ai"));
    assert!(
        !ai.heard()
            .iter()
            .any(|it| it.starts_with("GET /v1") && it.contains(KEY))
    );

    assert_eq!(window.connects("Home", &ai.address, KEY), None);
    for line in ["ai home/small", "ai-agent on"] {
        assert_eq!(window.does(line), None);
    }
    drop(window);
    pc.quit();
    // Somebody changes the address in the file.
    let settings = std::fs::read_to_string(pc.file("settings.toml")).unwrap();
    let changed = settings.replace(&ai.address, &other.address);
    assert_ne!(settings, changed);
    std::fs::write(pc.file("settings.toml"), changed).unwrap();
    says(pc.window().hears().1.as_ref(), "connected again");
    assert!(other.heard().is_empty());
}

#[test]
fn an_answer_stops_when_it_isnt_wanted_or_allowed_any_more() {
    let ai = PretendAi::new(Manner::Hangs);
    let pc = Pc::new();
    let (mut window, mut link) = (pc.window(), pc.link());
    assert_eq!(window.connects("Home", &ai.address, KEY), None);
    assert_eq!(window.does("ai home/small"), None);

    let hung_up = |times: usize| {
        let began = Instant::now();
        while ai.heard().iter().filter(|it| *it == "hung up").count() < times {
            assert!(began.elapsed() < WAIT, "it hung up {times} times");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    let begins = |link: &mut Tool| {
        let n = link.asks();
        while !matches!(link.next(), Tell::Words { .. }) {}
        n
    };

    assert_eq!(window.does("ai-link on"), None);
    let n = begins(&mut link);
    link.last -= 1;
    link.say(|n| Ask::Stop { n });
    says(link.done(n).1.as_ref(), "stopped");
    hung_up(1);

    let n = begins(&mut link);
    assert_eq!(window.does("ai-link off"), None);
    says(link.done(n).1.as_ref(), "stopped");
    hung_up(2);

    assert_eq!(window.does("ai-link on"), None);
    let n = begins(&mut link);
    assert_eq!(window.does("disconnect home"), None);
    says(link.done(n).1.as_ref(), "stopped");
    hung_up(3);

    assert_eq!(window.connects("Home", &ai.address, KEY), None);
    assert_eq!(window.does("ai home/small"), None);
    // With the last AI gone, the next one starts with every switch off.
    says(link.hears().1.as_ref(), "until you turn that on");
    assert_eq!(window.does("ai-link on"), None);
    begins(&mut link);
    drop(link);
    hung_up(4);
}
