//! Bombers as it is installed, and programs that stand in for its own.
#![allow(dead_code, reason = "each test uses some of it")]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use bombers_brain::store::Store;
use shared::see::{See, Seen};
use shared::{Ask, Do, FOLDER, Home, Look, NewAi, Question, Secret, Speaker, State, Tell, Turn};

#[path = "../folder/mod.rs"]
mod folder;

use folder::Folder;

pub const WAIT: Duration = Duration::from_secs(20);
pub const KEY: &str = "pretend-key-73519";
pub const SECRET_WORDS: &str = "what the user asked";

/// Bombers as it is installed, with a folder of its own.
pub struct Pc {
    folder: Folder,
    pub connected: Vec<&'static str>,
}

impl Pc {
    pub fn new() -> Self {
        let pc = Self {
            folder: Folder::new(),
            connected: vec!["home", "other", "wrong"],
        };
        std::fs::write(pc.file("settings.toml"), "background = 'off'").unwrap();
        let here = Path::new(env!("CARGO_BIN_EXE_bombers"));
        let tool = here.with_file_name("examples").join("tool.exe");
        for folder in ["program", "elsewhere"] {
            std::fs::create_dir(pc.file(folder)).unwrap();
        }
        std::fs::copy(here, pc.program()).unwrap();
        for name in [
            "program/happy-mask.exe",
            "program/bottle.exe",
            "program/stranger.exe",
            "elsewhere/happy-mask.exe",
        ] {
            std::fs::copy(&tool, pc.file(name)).unwrap();
        }
        pc
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn program(&self) -> PathBuf {
        self.file("program/bombers.exe")
    }

    pub fn home(&self) -> Home {
        Home::new(self.folder.path().into()).unwrap()
    }

    pub fn runs(&self, name: &str) -> Tool {
        self.runs_as(name, None)
    }

    fn runs_as(&self, name: &str, look: Option<&Look>) -> Tool {
        let look = look.map(|look| serde_json::to_string(look).unwrap());
        let mut program = Command::new(self.file(name))
            .arg(self.program())
            .args(look)
            .env(FOLDER, self.folder.path())
            // Or the user's own notes and apps would be the ones that are tested.
            .env_remove("TATL_HOME")
            .env_remove("LINK_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (tell, heard) = channel();
        let out = BufReader::new(program.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                let _ = tell.send(line);
            }
        });
        let mut tool = Tool {
            says: program.stdin.take(),
            program,
            heard,
            all: String::new(),
            state: None,
            seen: BTreeMap::new(),
            last: 0,
        };
        while tool.state.is_none() {
            tool.next();
        }
        tool
    }

    pub fn window(&self) -> Tool {
        self.runs("program/happy-mask.exe")
    }

    /// The one that is drawn, with what it can do itself.
    pub fn window_that(&self, look: &Look) -> Tool {
        self.runs_as("program/happy-mask.exe", Some(look))
    }

    pub fn link(&self) -> Tool {
        self.runs("program/bottle.exe")
    }

    pub fn quit(&self) {
        assert_eq!(self.window().does("quit"), None);
        let began = Instant::now();
        while self.home().claim().unwrap().is_none() {
            assert!(began.elapsed() < WAIT, "the brain has gone");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Everything Bombers wrote down.
    pub fn written(&self) -> String {
        let files = std::fs::read_dir(self.folder.path()).unwrap();
        let files = files.map(|file| file.unwrap().path());
        let files = files.filter(|file| file.is_file() && !file.ends_with("bombers.lock"));
        let read = files.map(|file| String::from_utf8_lossy(&std::fs::read(file).unwrap()).into());
        read.collect::<Vec<String>>().join("\n")
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        // Nothing stays in Windows' store, whatever went wrong.
        for ai in &self.connected {
            let _ = Store::new(&self.home()).forget(ai);
        }
        let _ = Store::new(&self.home()).forget_lock();
        if !std::thread::panicking() {
            self.quit();
        }
    }
}

pub struct Tool {
    says: Option<ChildStdin>,
    program: Child,
    heard: Receiver<String>,
    pub all: String,
    pub state: Option<State>,
    /// The newest of each, since a change is told before the one who made it hears that it's done.
    pub seen: BTreeMap<See, Seen>,
    pub last: u64,
}

impl Drop for Tool {
    fn drop(&mut self) {
        // Hearing no more is what makes it leave.
        drop(self.says.take());
        let _ = self.program.wait();
    }
}

impl Tool {
    pub fn next(&mut self) -> Tell {
        let line = self.heard.recv_timeout(WAIT).expect("something is said");
        self.all.push_str(&line);
        let tell = serde_json::from_str(&line).unwrap();
        if let Tell::Seen { see, seen } = &tell {
            self.seen.insert(see.clone(), (**seen).clone());
        }
        match (&tell, &mut self.state) {
            (Tell::State(state), _) => self.state = Some(state.clone()),
            (Tell::List(list), Some(state)) => state.list = list.clone(),
            (Tell::Chosen(chosen), Some(state)) => state.chosen = chosen.clone(),
            (Tell::Mixer(mixer), Some(state)) => state.mixer = mixer.clone(),
            (Tell::Lock(lock), Some(state)) => state.lock = lock.clone(),
            _ => {}
        }
        tell
    }

    pub fn say(&mut self, ask: impl FnOnce(u64) -> Ask) -> u64 {
        self.last += 1;
        let line = serde_json::to_string(&ask(self.last)).unwrap();
        writeln!(self.says.as_ref().unwrap(), "{line}").unwrap();
        self.last
    }

    /// What it said until it was done, and what was wrong.
    pub fn done(&mut self, wanted: u64) -> (String, Option<String>) {
        let mut said = String::new();
        loop {
            match self.next() {
                Tell::Words { n, words } if n == wanted => said.push_str(&words),
                Tell::Done { n, trouble } if n == wanted => return (said, trouble),
                _ => {}
            }
        }
    }

    pub fn does(&mut self, line: &str) -> Option<String> {
        let what = Do::read(line).unwrap();
        let n = self.say(|n| Ask::Do { n, what });
        self.done(n).1
    }

    pub fn gives_key(&mut self, line: &str, key: &str) -> Option<String> {
        let what = Do::read(line).unwrap();
        let key = Some(key.parse().unwrap());
        let from = None;
        let n = self.say(|n| Ask::Key { n, what, key, from });
        self.done(n).1
    }

    pub fn connects(&mut self, name: &str, address: &str, key: &str) -> Option<String> {
        let ai = NewAi {
            name: name.into(),
            address: address.into(),
            key: Some(Secret::new(key)),
        };
        let n = self.say(|n| Ask::Connect { n, ai });
        self.done(n).1
    }

    pub fn asks(&mut self) -> u64 {
        let question = Question {
            rules: Some("Be kind".into()),
            turns: vec![Turn {
                by: Speaker::Person,
                words: SECRET_WORDS.into(),
            }],
        };
        self.say(|n| Ask::Question { n, question })
    }

    pub fn hears(&mut self) -> (String, Option<String>) {
        let n = self.asks();
        self.done(n)
    }

    pub fn has(&self, id: &str) -> bool {
        let state = self.state.as_ref().unwrap();
        state.list.iter().any(|thing| thing.id == id)
    }
}

pub fn says(trouble: Option<&String>, what: &str) {
    let trouble = trouble.expect("it says what is wrong");
    assert!(trouble.contains(what), "{trouble}");
    assert!(!trouble.contains(KEY), "{trouble}");
}
