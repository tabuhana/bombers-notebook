//! The apps that were added with Link. Bombers runs Link's program and never opens an app's own
//! files: they come from strangers.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use shared::{Choice, Home, typed};
use tokio::sync::mpsc::UnboundedSender;

use crate::room::News;

/// It lies beside this program.
const PROGRAM: &str = "bottle.exe";
/// Where Link keeps its apps.
const FOLDER: &str = "LINK_HOME";
const WAIT: Duration = Duration::from_secs(10);
/// More than this was never meant to be read.
const MOST: u64 = 1 << 20;
const LONGEST_NAME: usize = 60;

/// Who asked, and with which number.
type Asked = (u64, u64);

pub enum Word {
    /// None when Link couldn't say.
    Here(Option<Vec<Choice>>),
    /// It is open, or why it isn't.
    Opened(Asked, Option<String>),
}

pub struct Apps {
    program: PathBuf,
    folder: Option<PathBuf>,
    say: UnboundedSender<News>,
    pub all: Vec<Choice>,
    is_reading: bool,
    /// Something can have changed since that began.
    is_asked_again: bool,
}

impl Apps {
    pub fn new(home: &Home, say: UnboundedSender<News>) -> Self {
        let program = std::env::current_exe().unwrap_or_default();
        // A test never sees the user's own apps, unless it says where they are itself.
        let is_said = home.is_the_usual() || std::env::var_os(FOLDER).is_some();
        Self {
            program: program.with_file_name(PROGRAM),
            folder: (!is_said).then(|| home.folder.join("link")),
            say,
            all: Vec::new(),
            is_reading: false,
            is_asked_again: false,
        }
    }

    pub fn read(&mut self) {
        if std::mem::replace(&mut self.is_reading, true) {
            self.is_asked_again = true;
            return;
        }
        let (program, say) = (self.run(&["list", "--json"]), self.say.clone());
        let is_there = self.program.exists();
        thread::spawn(move || {
            // Without Link there are none.
            let all = if is_there {
                ask(program)
            } else {
                Some(Vec::new())
            };
            let _ = say.send(News::Apps(Word::Here(all)));
        });
    }

    /// Whether there are others now.
    pub fn heard(&mut self, all: Option<Vec<Choice>>) -> bool {
        self.is_reading = false;
        if std::mem::take(&mut self.is_asked_again) {
            self.read();
        }
        let Some(all) = all.filter(|all| *all != self.all) else {
            return false;
        };
        self.all = all;
        true
    }

    /// Whether it can't be shown inside Bombers' window.
    pub fn has_own_window(&self, id: &str) -> bool {
        self.all.iter().any(|app| app.id == id && app.own_window)
    }

    /// `Word::Opened` comes once its window is there. It stays when Bombers quits.
    pub fn open(&self, asked: Asked, id: &str) {
        let (program, say) = (self.run(&["open", id, "--json"]), self.say.clone());
        thread::spawn(move || {
            let opened = |trouble| drop(say.send(News::Apps(Word::Opened(asked, trouble))));
            opens(program, &opened);
        });
    }

    fn run(&self, words: &[&str]) -> Command {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let mut program = Command::new(&self.program);
        program
            .args(words)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);
        if let Some(folder) = &self.folder {
            program.env(FOLDER, folder);
        }
        program
    }
}

/// All it says, from a thread of its own, so that neither fills up while the other is read.
fn hears(from: Option<impl Read + Send + 'static>) -> impl FnOnce(Duration) -> Option<String> {
    let (tell, heard) = channel();
    thread::spawn(move || {
        let mut said = Vec::new();
        if let Some(from) = from {
            let mut from = from.take(MOST);
            let _ = from.read_to_end(&mut said);
            // It would stop if nobody read the rest.
            let _ = std::io::copy(&mut from.into_inner(), &mut std::io::sink());
        }
        let _ = tell.send(String::from_utf8_lossy(&said).into_owned());
    });
    move |wait| heard.recv_timeout(wait).ok()
}

fn ask(mut program: Command) -> Option<Vec<Choice>> {
    let mut program = program.stderr(Stdio::null()).spawn().ok()?;
    let said = hears(program.stdout.take())(WAIT);
    if said.is_none() {
        let _ = program.kill();
    }
    let is_good = program.wait().ok()?.success();
    read(&said.filter(|_| is_good)?)
}

fn opens(mut program: Command, opened: &impl Fn(Option<String>)) {
    let mut program = match program.spawn() {
        Ok(program) => program,
        Err(why) => return opened(Some(format!("Link can't be started: {why}"))),
    };
    let troubles = hears(program.stderr.take());
    let mut is_open = false;
    if let Some(says) = program.stdout.take() {
        // Read to the end, or it would have nobody to talk to.
        for line in BufReader::new(says).lines().map_while(Result::ok) {
            let now = serde_json::from_str::<Now>(&line).map(|line| line.now);
            if !is_open && now.is_ok_and(|now| now == "open") {
                is_open = true;
                opened(None);
            }
        }
    }
    let why = ended(&mut program, troubles);
    if !is_open {
        opened(why);
    }
}

fn ended(program: &mut Child, troubles: impl FnOnce(Duration) -> Option<String>) -> Option<String> {
    // One that was open already is only brought to the front.
    if program.wait().is_ok_and(|code| code.success()) {
        return None;
    }
    let why = troubles(WAIT).unwrap_or_default();
    let why = plain(why.trim(), 400);
    Some(if why.is_empty() {
        "The app didn't open, and Link doesn't say why".into()
    } else {
        why
    })
}

#[derive(Deserialize)]
struct Now {
    now: String,
}

#[derive(Deserialize)]
struct Said {
    apps: Vec<App>,
}

#[derive(Deserialize)]
struct App {
    id: String,
    name: String,
    owner: String,
    icon: Option<Icon>,
    // A Link from before there were any doesn't say.
    #[serde(default)]
    own_window: bool,
}

#[derive(Deserialize)]
struct Icon {
    file: String,
}

fn read(said: &str) -> Option<Vec<Choice>> {
    let mut apps = serde_json::from_str::<Said>(said).ok()?.apps;
    // Another one couldn't be typed, or given a key.
    apps.retain(|app| !app.id.is_empty() && typed(&app.id) == app.id && !app.id.starts_with('-'));
    let names: Vec<String> = apps
        .iter()
        .map(|app| plain(&app.name, LONGEST_NAME))
        .collect();
    let all = apps.iter().zip(&names).map(|(app, name)| {
        let owner = plain(&app.owner, LONGEST_NAME);
        let is_only = names.iter().filter(|one| typed(one) == typed(name)).count() == 1;
        let shown = match name.is_empty() {
            true => app.id.clone(),
            false if is_only => name.clone(),
            false => format!("{name} ({owner})"),
        };
        let icon = app.icon.as_ref().map(|icon| &icon.file);
        Choice {
            picture: icon.filter(|file| Path::new(file).is_absolute()).cloned(),
            own_window: app.own_window,
            ..Choice::new(&app.id, &shown, &format!("{owner} added app link github"))
        }
    });
    Some(all.collect())
}

/// Strangers chose these words. Nothing in them may hide or turn around what is beside them.
fn plain(words: &str, longest: usize) -> String {
    let turns = |letter: char| matches!(letter, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    let words = words.chars().filter(|letter| !turns(*letter));
    let words = words.map(|letter| if letter.is_control() { ' ' } else { letter });
    let words: String = words.collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    words
        .chars()
        .take(longest)
        .collect::<String>()
        .trim_end()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_link_says_is_read_and_two_of_one_name_are_told_apart() {
        let app = |id: &str, name: &str, owner: &str, icon: &str| {
            format!(
                r#"{{"id":"{id}","name":"{name}","owner":"{owner}","day":"2026-12-15","icon":{icon}}}"#
            )
        };
        let apps = [
            app(
                "a-board",
                "Board",
                "a",
                r#"{"file":"D:\\apps\\icon.png","size":16}"#,
            ),
            app("b-board", "board", "b", "null"),
            app(
                "c-paint",
                "Paint\\u202e\\n",
                "c",
                r#"{"file":"icon.png","size":16}"#,
            ),
            app("Not This", "x", "x", "null"),
            app("--json", "x", "x", "null"),
        ];
        let all = read(&format!(r#"{{"apps":[{}]}}"#, apps.join(","))).unwrap();
        let shown: Vec<_> = all
            .iter()
            .map(|app| (app.id.as_str(), app.name.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("a-board", "Board (a)"),
                ("b-board", "board (b)"),
                ("c-paint", "Paint")
            ]
        );
        assert_eq!(all[0].picture.as_deref(), Some("D:\\apps\\icon.png"));
        assert!(all[1].picture.is_none() && all[2].picture.is_none());
        assert!(read("no apps").is_none());
        assert!(!all.iter().any(|app| app.own_window));

        let fort = app("d-fort", "Fort", "d", r#"null,"own_window":true"#);
        let all = read(&format!(r#"{{"apps":[{fort}]}}"#)).unwrap();
        assert!(all[0].own_window);
    }
}
