//! What is the same for everybody and doesn't come with Bombers: games, what they need, the
//! outlines under the weather map. Astral has it, and `cup` fetches and checks it. Each version is
//! in a folder of its own that never changes, so one that is open stays whole while a newer one
//! comes. What is here works without the internet.
//!
//! Nothing of the user's may ever be kept in these folders: they are cleared when they are old,
//! or when the disk gets full.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use shared::see::Fetched;
use shared::{Home, VERSION};
use sysinfo::Disks;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout};

/// It lies beside this program.
const PROGRAM: &str = "cup.exe";
/// Where `cup` keeps its own things, and which Astral it asks.
const CUP_HOME: &str = "CUP_HOME";
const CUP_ASTRAL: &str = "CUP_ASTRAL";
const LEDGER: &str = "library.json";
/// What is on its way out.
const GONE: &str = ".gone";

/// A newer one is looked for this often, while somebody looks at it.
const CHECKED_FOR: Duration = Duration::from_hours(24);
const LOOKS_EVERY: Duration = Duration::from_mins(30);
/// After no internet, and after anything else.
const SOON: Duration = Duration::from_secs(30);
const LATER: Duration = Duration::from_mins(10);
/// Longer than this without a word, and it is stuck.
const SILENT: Duration = Duration::from_mins(2);
/// Stays free for everything else on the PC.
const LEFT_FREE: u64 = 1 << 30;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct One {
    thing: String,
    version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    #[serde(flatten)]
    one: One,
    needs: Vec<One>,
    used: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Newest {
    version: String,
    /// When Astral said so.
    checked: Timestamp,
}

/// All that was ever put in the folder and not cleared yet. Nothing else in there is touched.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Ledger {
    copies: Vec<Kept>,
    /// Of what somebody asked for. The rest is only here because one of these needs it.
    newest: BTreeMap<String, Newest>,
}

impl Ledger {
    fn copy(&self, one: &One) -> Option<&Kept> {
        self.copies.iter().find(|copy| copy.one == *one)
    }

    /// With all they need, and what that needs.
    fn with_needs(&self, ones: impl IntoIterator<Item = One>) -> BTreeSet<One> {
        let mut found = BTreeSet::new();
        let mut todo: Vec<One> = ones.into_iter().collect();
        while let Some(one) = todo.pop() {
            if let Some(copy) = self.copy(&one) {
                todo.extend(
                    copy.needs
                        .iter()
                        .filter(|one| !found.contains(*one))
                        .cloned(),
                );
            }
            found.insert(one);
        }
        found
    }

    fn of(&self, thing: &str) -> Option<One> {
        Some(One {
            thing: thing.into(),
            version: self.newest.get(thing)?.version.clone(),
        })
    }
}

#[derive(Default)]
struct Inner {
    ledger: Ledger,
    /// By each that has something open, so one can be in here twice.
    open: Vec<BTreeSet<One>>,
}

pub struct Library {
    folder: PathBuf,
    program: PathBuf,
    /// What `cup` is told besides, in a test.
    told: Vec<(&'static str, OsString)>,
    /// A test never meets the real Astral.
    has_astral: bool,
    inner: Mutex<Inner>,
}

/// While it is there, nothing of these is cleared.
struct Open<'a> {
    library: &'a Library,
    ones: BTreeSet<One>,
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        let mut inner = self.library.inner();
        let at = inner.open.iter().position(|ones| *ones == self.ones);
        at.map(|at| inner.open.swap_remove(at));
    }
}

struct Not {
    why: String,
    again: Duration,
}

impl Not {
    fn later(why: impl Into<String>) -> Self {
        Self {
            why: why.into(),
            again: LATER,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "now", rename_all = "kebab-case")]
enum Line {
    Getting {
        done: u64,
        size: u64,
        /// The most it takes on the disk while it comes, packed and unpacked together.
        room: u64,
    },
    Here {
        #[serde(flatten)]
        one: One,
        #[serde(default)]
        needs: Vec<One>,
        /// Not when there was no internet to ask whether there is a newer one.
        #[serde(default = "yes")]
        checked: bool,
    },
    Not {
        why: String,
        text: String,
    },
    /// Something a newer `cup` says.
    #[serde(other)]
    Else,
}

fn yes() -> bool {
    true
}

/// Such as `game/chess`.
fn is_thing(thing: &str) -> bool {
    thing.split('/').all(|part| {
        let is_letter = |letter: char| matches!(letter, 'a'..='z' | '0'..='9' | '-');
        // Or it would be a word for `cup` itself.
        let begins = !part.is_empty() && !part.starts_with('-');
        begins && part.len() <= 64 && part.chars().all(is_letter)
    })
}

fn is_version(version: &str) -> bool {
    let is_letter = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '.');
    let is_end = |end: Option<char>| end.is_some_and(|letter| letter != '.');
    (1..=80).contains(&version.len())
        && version.chars().all(is_letter)
        && is_end(version.chars().next())
        && is_end(version.chars().last())
}

impl One {
    fn is_right(&self) -> bool {
        is_thing(&self.thing) && is_version(&self.version)
    }
}

impl Library {
    pub fn open(home: &Home) -> Self {
        let program = std::env::current_exe().unwrap_or_default();
        let is_usual = home.is_the_usual();
        let local = std::env::var_os("LOCALAPPDATA").filter(|_| is_usual);
        let is_said = is_usual || std::env::var_os(CUP_HOME).is_some();
        let library = Self {
            folder: match local {
                Some(local) => PathBuf::from(local).join("bombers").join("library"),
                None => home.folder.join("library"),
            },
            program: program.with_file_name(PROGRAM),
            told: match is_said {
                true => Vec::new(),
                false => vec![(CUP_HOME, home.folder.join("communion").into())],
            },
            has_astral: is_usual || std::env::var_os(CUP_ASTRAL).is_some(),
            inner: Mutex::default(),
        };
        library.begin();
        library
    }

    /// What was old the last time is cleared now, when nothing has it open.
    fn begin(&self) {
        // Without one that can be read, everything is fetched again when it is asked for.
        let ledger = fs::read(self.ledger()).ok();
        let ledger = ledger.and_then(|ledger| serde_json::from_slice::<Ledger>(&ledger).ok());
        let mut ledger = ledger.unwrap_or_default();
        // It says what is deleted, so it is only believed where it can be right.
        ledger.copies.retain(|copy| copy.one.is_right());
        // Something in there can have been open when it went.
        let _ = fs::remove_dir_all(self.folder.join(GONE));
        let mut inner = self.inner();
        inner.ledger = ledger;
        self.clear(&mut inner);
    }

    fn ledger(&self) -> PathBuf {
        self.folder.join(LEDGER)
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn place(&self, one: &One) -> PathBuf {
        let mut place = self.folder.clone();
        place.extend(one.thing.split('/'));
        place.join(&one.version)
    }

    /// Says how it is with this thing until it is stopped, and fetches it meanwhile. One that is
    /// here is said at once, and stays the same: a newer one is for the next time.
    pub async fn keep_up(&self, thing: &str, say: impl Fn(Fetched)) {
        let trouble = |why: String| Fetched {
            trouble: Some(why),
            ..Fetched::default()
        };
        if !is_thing(thing) {
            return say(trouble(format!("{thing} isn't something Astral can have")));
        }
        let mut open = None;
        let mut wait = Duration::ZERO;
        loop {
            if open.is_none()
                && let Some((fetched, now_open)) = self.take(thing)
            {
                say(fetched);
                open = Some(now_open);
            }
            sleep(std::mem::take(&mut wait)).await;
            if open.is_some() && self.is_checked(thing) {
                sleep(LOOKS_EVERY).await;
                continue;
            }
            let is_waited_for = open.is_none();
            let far = |done, size| {
                if is_waited_for {
                    say(Fetched {
                        far: Some((done, size)),
                        ..Fetched::default()
                    });
                }
            };
            match self.fetch(thing, far).await {
                Ok(true) => {}
                Ok(false) => wait = SOON,
                Err(not) => {
                    if is_waited_for {
                        say(trouble(not.why));
                    }
                    wait = not.again;
                }
            }
        }
    }

    /// The newest that is here, with what it needs. None when any of it is missing.
    fn take(&self, thing: &str) -> Option<(Fetched, Open<'_>)> {
        let mut inner = self.inner();
        let one = inner.ledger.of(thing)?;
        let ones = inner.ledger.with_needs([one.clone()]);
        let is_here = |one: &One| inner.ledger.copy(one).is_some() && self.place(one).is_dir();
        if !ones.iter().all(is_here) {
            inner.ledger.newest.remove(thing);
            return None;
        }
        let now = Timestamp::now();
        let used = inner.ledger.copies.iter_mut();
        used.filter(|copy| ones.contains(&copy.one))
            .for_each(|copy| copy.used = now);
        self.keep(&inner.ledger);
        inner.open.push(ones.clone());
        let folder = |one: &One| self.place(one).to_string_lossy().into_owned();
        let needs = ones.iter().filter(|need| **need != one);
        let fetched = Fetched {
            folder: Some(folder(&one)),
            needs: needs
                .map(|need| (need.thing.clone(), folder(need)))
                .collect(),
            ..Fetched::default()
        };
        let library = self;
        Some((fetched, Open { library, ones }))
    }

    fn is_checked(&self, thing: &str) -> bool {
        let inner = self.inner();
        let newest = inner.ledger.newest.get(thing);
        newest.is_some_and(|newest| crate::weather::is_good(newest.checked, CHECKED_FOR))
    }

    /// Losing it costs a fetch, so it is no reason to stop.
    fn keep(&self, ledger: &Ledger) {
        let Ok(said) = serde_json::to_vec(ledger) else {
            return;
        };
        let new = self.ledger().with_extension("new");
        let _ = fs::write(&new, said).and_then(|()| fs::rename(&new, self.ledger()));
    }

    fn start(&self, thing: &str) -> Result<Child, Not> {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        if !self.has_astral {
            let why =
                format!("This is a test, and {CUP_ASTRAL} doesn't say which Astral it is for");
            return Err(Not::later(why));
        }
        let made = fs::create_dir_all(&self.folder);
        made.map_err(|why| Not::later(format!("There is no place to keep it: {why}")))?;
        let mut cup = Command::new(&self.program);
        cup.args(["get", thing, "--into"])
            .arg(&self.folder)
            .args(["--bombers", &VERSION.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            // Nobody waits for it any more. It goes on from there the next time.
            .kill_on_drop(true)
            .envs(self.told.iter().map(|(name, value)| (name, value)));
        cup.spawn().map_err(|why| match why.kind() {
            io::ErrorKind::NotFound => Not::later("Communion fetches it, and it isn't here"),
            _ => Not::later(format!("Communion can't be started: {why}")),
        })
    }

    /// Whether Astral said that it is the newest.
    async fn fetch(&self, thing: &str, far: impl Fn(u64, u64)) -> Result<bool, Not> {
        let stopped = || Not::later("It stopped coming, and nothing says why");
        let mut cup = self.start(thing)?;
        let mut lines = BufReader::new(cup.stdout.take().ok_or_else(stopped)?).lines();
        let (mut came, mut has_room, mut is_newest) = (Vec::new(), false, true);
        loop {
            let line = timeout(SILENT, lines.next_line()).await;
            let Some(line) = line.map_err(|_| stopped())?.map_err(|_| stopped())? else {
                break;
            };
            match serde_json::from_str(&line) {
                Ok(Line::Getting { done, size, room }) => {
                    if !std::mem::replace(&mut has_room, true) {
                        self.make_room(room.saturating_sub(done), free)?;
                    }
                    far(done, size);
                }
                Ok(Line::Here {
                    one,
                    needs,
                    checked,
                }) => {
                    came.push((one, needs));
                    is_newest &= checked;
                }
                Ok(Line::Not { why, text }) => {
                    let again = if why == "no-internet" { SOON } else { LATER };
                    return Err(Not { why: text, again });
                }
                Ok(Line::Else) | Err(_) => {}
            }
        }
        let is_good = cup.wait().await.is_ok_and(|end| end.success());
        if !is_good || came.last().is_none_or(|(one, _)| one.thing != thing) {
            return Err(stopped());
        }
        self.came(came, is_newest)
            .map(|()| is_newest)
            .ok_or_else(|| Not::later("What came isn't whole"))
    }

    /// None when any of it isn't where it has to be.
    fn came(&self, came: Vec<(One, Vec<One>)>, is_newest: bool) -> Option<()> {
        let mut inner = self.inner();
        let is_known = |one: &One| {
            let is_new = came.iter().any(|(new, _)| new == one);
            one.is_right() && (is_new || inner.ledger.copy(one).is_some())
        };
        let is_whole = came.iter().all(|(one, needs)| {
            is_known(one) && self.place(one).is_dir() && needs.iter().all(is_known)
        });
        let (asked, _) = came.last().filter(|_| is_whole)?.clone();
        let now = Timestamp::now();
        for (one, needs) in came {
            inner.ledger.copies.retain(|copy| copy.one != one);
            inner.ledger.copies.push(Kept {
                one,
                needs,
                used: now,
            });
        }
        let newest = Newest {
            version: asked.version,
            checked: match is_newest {
                true => now,
                false => Timestamp::UNIX_EPOCH,
            },
        };
        inner.ledger.newest.insert(asked.thing, newest);
        self.clear(&mut inner);
        Some(())
    }

    /// What nothing needs any more, unless it is open.
    fn clear(&self, inner: &mut Inner) {
        let things: Vec<String> = inner.ledger.newest.keys().cloned().collect();
        let newest = things.iter().filter_map(|thing| inner.ledger.of(thing));
        let mut stays = inner.ledger.with_needs(newest);
        stays.extend(inner.open.iter().flatten().cloned());
        let copies = std::mem::take(&mut inner.ledger.copies).into_iter();
        inner.ledger.copies = copies
            .filter(|copy| stays.contains(&copy.one) || !self.delete(&copy.one))
            .collect();
        if self.folder.is_dir() {
            self.keep(&inner.ledger);
        }
    }

    /// Whether it is gone. Windows doesn't let a folder move while something in it is open, and
    /// then all of it stays.
    fn delete(&self, one: &One) -> bool {
        let place = self.place(one);
        if !place.exists() {
            return true;
        }
        let gone = self.folder.join(GONE);
        let _ = fs::remove_dir_all(&gone);
        let to = gone.join(Timestamp::now().as_nanosecond().to_string());
        let moved = fs::create_dir_all(&gone).and_then(|()| fs::rename(&place, to));
        let _ = fs::remove_dir_all(&gone);
        moved.is_ok()
    }

    /// What wasn't used for the longest goes first, and never what is open.
    fn make_room(&self, size: u64, free: impl Fn(&Path) -> Option<u64>) -> Result<(), Not> {
        let needed = size.saturating_add(LEFT_FREE);
        let mut inner = self.inner();
        loop {
            // When Windows doesn't say, `cup` finds out.
            let Some(free) = free(&self.folder).filter(|free| *free < needed) else {
                return Ok(());
            };
            let is_open = |one: &One| inner.open.iter().any(|ones| ones.contains(one));
            let things = inner.ledger.newest.keys();
            let ones = things.filter_map(|thing| inner.ledger.of(thing));
            let old = ones.filter(|one| !is_open(one));
            let old = old.min_by_key(|one| inner.ledger.copy(one).map(|copy| copy.used));
            let Some(old) = old else {
                let more = (needed - free).div_ceil(1 << 20);
                let why = format!("The disk is too full for it. It needs {more} MB more");
                return Err(Not::later(why));
            };
            inner.ledger.newest.remove(&old.thing);
            self.clear(&mut inner);
        }
    }
}

/// On the disk this is on.
fn free(folder: &Path) -> Option<u64> {
    let disks = Disks::new_with_refreshed_list().ok()?;
    let mine = disks
        .iter()
        .filter(|disk| folder.starts_with(disk.mount_point()));
    let mine = mine.max_by_key(|disk| disk.mount_point().as_os_str().len());
    mine.map(sysinfo::Disk::available_space)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, Write};
    use std::process::{Child as Program, ChildStdin, ChildStdout};

    use serde_json::{Value, json};
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    use super::*;

    /// A `cup` that says these lines, and what Astral would have sent is there.
    fn library(folder: &Path, lines: &[&str], code: u8) -> Library {
        let mut says = String::from("@echo off\r\necho x>>\"%~dp0asked\"\r\n");
        for line in lines {
            let Ok(Line::Here { one, .. }) = serde_json::from_str(line) else {
                says += &format!("echo {line}\r\n");
                continue;
            };
            let place = format!("{}\\{}", one.thing.replace('/', "\\"), one.version);
            says += &format!("mkdir \"%~4\\{place}\" 2>nul\r\necho {line}\r\n");
        }
        says += &format!("exit /b {code}\r\n");
        let program = folder.join("cup.cmd");
        fs::write(&program, says).unwrap();
        let library = Library {
            folder: folder.join("library"),
            program,
            told: vec![(CUP_HOME, folder.join("communion").into())],
            has_astral: true,
            inner: Mutex::default(),
        };
        library.begin();
        library
    }

    const GETTING: &str = r#"{"now":"getting","thing":"game/chess","done":5,"size":9,"room":20}"#;
    const FUSE: &str = r#"{"now":"here","thing":"fuse","version":"f1","size":4,"needs":[]}"#;
    const CHESS: &str = r#"{"now":"here","thing":"game/chess","version":"c1","needs":[{"thing":"fuse","version":"f1"}]}"#;
    const NEWER: &str = r#"{"now":"here","thing":"game/chess","version":"c2","needs":[]}"#;
    const OFFLINE: &str = r#"{"now":"not","why":"no-internet","text":"There is no internet"}"#;

    async fn next(hears: &mut UnboundedReceiver<Fetched>) -> Fetched {
        let wait = Duration::from_secs(20);
        timeout(wait, hears.recv()).await.unwrap().unwrap()
    }

    /// What it says until this many have come. Then nobody looks any more.
    async fn says(library: &Library, thing: &str, many: usize) -> Vec<Fetched> {
        let (say, mut hears) = unbounded_channel();
        let hear = async {
            let mut heard = Vec::new();
            while heard.len() < many {
                heard.push(next(&mut hears).await);
            }
            heard
        };
        tokio::select! {
            () = library.keep_up(thing, |fetched| drop(say.send(fetched))) => {
                hears.recv().await.into_iter().collect()
            }
            heard = hear => heard,
        }
    }

    fn asked(folder: &Path) -> usize {
        let asked = fs::read_to_string(folder.join("asked")).unwrap_or_default();
        asked.lines().count()
    }

    fn is_there(library: &Library, thing: &str, version: &str) -> bool {
        let (thing, version) = (thing.into(), version.into());
        library.place(&One { thing, version }).is_dir()
    }

    fn make_old(library: &Library) {
        let mut inner = library.inner();
        let all = inner.ledger.newest.values_mut();
        all.for_each(|newest| newest.checked = Timestamp::UNIX_EPOCH);
    }

    #[tokio::test]
    async fn it_comes_once_with_what_it_needs_and_is_there_without_the_internet() {
        let folder = tempfile::tempdir().unwrap();
        let online = library(folder.path(), &[GETTING, FUSE, CHESS], 0);
        let heard = says(&online, "game/chess", 2).await;
        assert_eq!(heard[0].far, Some((5, 9)));
        let here = &heard[1];
        assert!(
            here.folder
                .as_ref()
                .unwrap()
                .ends_with(r"library\game\chess\c1")
        );
        assert!(here.needs["fuse"].ends_with(r"library\fuse\f1"));
        assert_eq!(says(&online, "game/chess", 1).await[0], *here);
        assert_eq!(asked(folder.path()), 1);

        let offline = library(folder.path(), &[OFFLINE], 1);
        make_old(&offline);
        assert_eq!(says(&offline, "game/chess", 1).await[0], *here);
        let other = &says(&offline, "game/pinball", 1).await[0];
        assert_eq!(other.trouble.as_deref(), Some("There is no internet"));
    }

    #[tokio::test]
    async fn one_that_couldnt_be_checked_is_used_and_asked_for_again() {
        let folder = tempfile::tempdir().unwrap();
        let old = CHESS.replace(r#""needs""#, r#""checked":false,"needs""#);
        let library = library(folder.path(), &[FUSE, &old], 0);
        assert!(says(&library, "game/chess", 1).await[0].folder.is_some());
        assert!(!library.is_checked("game/chess"));
        assert_eq!(asked(folder.path()), 1);
    }

    #[tokio::test]
    async fn a_newer_one_is_for_the_next_time_and_the_old_one_goes_when_it_is_closed() {
        let folder = tempfile::tempdir().unwrap();
        let first = library(folder.path(), &[FUSE, CHESS], 0);
        says(&first, "game/chess", 1).await;

        let library = library(folder.path(), &[NEWER], 0);
        make_old(&library);
        let (old, open) = library.take("game/chess").unwrap();
        assert!(library.fetch("game/chess", |_, _| {}).await.is_ok());
        assert!(is_there(&library, "game/chess", "c1") && is_there(&library, "fuse", "f1"));
        assert!(old.folder.unwrap().ends_with("c1"));
        drop(open);
        let now = library.take("game/chess").unwrap().0;
        assert!(now.folder.unwrap().ends_with("c2") && now.needs.is_empty());
        library.begin();
        assert!(!is_there(&library, "game/chess", "c1") && !is_there(&library, "fuse", "f1"));
        assert!(is_there(&library, "game/chess", "c2"));
    }

    #[tokio::test]
    async fn a_full_disk_loses_what_is_old_but_never_what_is_open_or_isnt_ours() {
        let folder = tempfile::tempdir().unwrap();
        let library = library(folder.path(), &[FUSE, CHESS], 0);
        says(&library, "game/chess", 1).await;
        let not_ours = library.folder.join("game/chess/mine");
        fs::create_dir(&not_ours).unwrap();
        let full = |_: &Path| Some(0);

        let (_, open) = library.take("game/chess").unwrap();
        assert!(library.make_room(1, full).is_err());
        assert!(is_there(&library, "game/chess", "c1") && is_there(&library, "fuse", "f1"));
        drop(open);
        assert!(library.make_room(1, full).is_err());
        assert!(!is_there(&library, "game/chess", "c1") && !is_there(&library, "fuse", "f1"));
        assert!(not_ours.is_dir());
        assert!(library.take("game/chess").is_none());
        assert!(library.make_room(1, |_| Some(u64::MAX)).is_ok());
    }

    #[tokio::test]
    async fn what_isnt_whole_or_leads_elsewhere_is_never_taken() {
        let folder = tempfile::tempdir().unwrap();
        // It needs one that never came.
        let broken = library(folder.path(), &[CHESS], 0);
        assert!(says(&broken, "game/chess", 1).await[0].trouble.is_some());
        // It says that it is here, and that it went wrong.
        let failed = library(folder.path(), &[FUSE, CHESS], 1);
        assert!(says(&failed, "game/chess", 1).await[0].trouble.is_some());
        let before = asked(folder.path());
        for thing in ["../chess", "game//chess", "", "Game", "a\\b", "--check"] {
            assert!(says(&failed, thing, 1).await[0].trouble.is_some());
        }
        assert_eq!(asked(folder.path()), before);
        for version in ["..", ".", "", "a/b", "a\\b", "c1."] {
            assert!(!is_version(version), "{version:?}");
        }
    }

    /// A real Astral with a library of its own.
    struct Shelf {
        program: Program,
        asks: Option<ChildStdin>,
        says: io::BufReader<ChildStdout>,
    }

    impl Shelf {
        fn open(folder: &Path) -> (Self, Library) {
            let path = |name| PathBuf::from(std::env::var_os(name).unwrap());
            let mut program = std::process::Command::new(path("SHELF"))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut shelf = Self {
                asks: program.stdin.take(),
                says: io::BufReader::new(program.stdout.take().unwrap()),
                program,
            };
            let first = shelf.hears();
            let said = |name: &str| first[name].as_str().unwrap().into();
            let library = Library {
                folder: folder.join("library"),
                program: path("CUP"),
                told: vec![
                    (CUP_HOME, folder.join("communion").into()),
                    (CUP_ASTRAL, said("astral")),
                    ("CUP_LIBRARY_KEY", said("key")),
                ],
                has_astral: true,
                inner: Mutex::default(),
            };
            library.begin();
            (shelf, library)
        }

        fn hears(&mut self) -> Value {
            let mut line = String::new();
            self.says.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        }

        fn does(&mut self, what: &Value) {
            writeln!(self.asks.as_ref().unwrap(), "{what}").unwrap();
            let said = self.hears();
            assert!(said["did"].is_string(), "{what}: {said}");
        }

        /// With one file in it, of this many bytes that can't be packed.
        fn puts(&mut self, id: &str, version: &str, more: Value, size: usize) {
            let folder = tempfile::tempdir().unwrap();
            let mut manifest = json!({ "id": id, "version": version, "ships": ["assets"] });
            let more = more.as_object().unwrap().clone();
            manifest.as_object_mut().unwrap().extend(more);
            fs::create_dir(folder.path().join("assets")).unwrap();
            let mut last = 1_u64;
            let bytes = std::iter::repeat_with(|| {
                last = last.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                (last >> 56) as u8
            });
            let bytes: Vec<u8> = bytes.take(size).collect();
            fs::write(folder.path().join("assets/one.bin"), bytes).unwrap();
            fs::write(folder.path().join("manifest.json"), manifest.to_string()).unwrap();
            self.does(&json!({ "put": folder.path() }));
        }
    }

    impl Drop for Shelf {
        fn drop(&mut self) {
            drop(self.asks.take());
            let _ = self.program.wait();
        }
    }

    /// `SHELF=<Astral's test "shelf"> CUP=<its cup.exe> OUTLINES=<their folder> cargo test -- --ignored real_cup`
    #[tokio::test]
    #[ignore = "needs a cup and an Astral that are built"]
    async fn the_real_cup_brings_what_is_there_whatever_happens_on_the_way() {
        const FUSE: &str = "engine/engine-3d";
        const CHESS: &str = "game/chess";
        let folder = tempfile::tempdir().unwrap();
        let (mut shelf, library) = Shelf::open(folder.path());
        let fuse = || json!({ "engine": "3d" });
        let needs = || json!({ "requiresEngine": { "id": "engine-3d", "version": "1.0.0" } });
        let far = |_, _| {};
        let size = |folder: &str| {
            let file = Path::new(folder).join("assets/one.bin");
            file.metadata().unwrap().len()
        };

        // A game comes with its Fuse.
        shelf.puts("engine-3d", "1.0.0", fuse(), 5_000);
        shelf.puts("chess", "1.0.0", needs(), 6_000);
        let (say, mut hears) = unbounded_channel();
        let here = async {
            loop {
                let heard = next(&mut hears).await;
                assert_eq!(heard.trouble, None);
                if heard.folder.is_some() {
                    return heard;
                }
            }
        };
        let here = tokio::select! {
            () = library.keep_up(CHESS, |fetched| drop(say.send(fetched))) => panic!("it left"),
            here = here => here,
        };
        assert_eq!(size(here.folder.as_ref().unwrap()), 6_000);
        assert_eq!(size(&here.needs[FUSE]), 5_000);

        // Only Fuse is newer. What is open keeps its own.
        let (_, open) = library.take(CHESS).unwrap();
        shelf.puts("engine-3d", "1.1.0", fuse(), 5_500);
        assert!(matches!(library.fetch(CHESS, far).await, Ok(true)));
        assert!(is_there(&library, FUSE, "1.0.0"));
        drop(open);
        let now = library.take(CHESS).unwrap().0;
        assert_eq!(size(&now.needs[FUSE]), 5_500);
        library.begin();
        assert!(!is_there(&library, FUSE, "1.0.0") && is_there(&library, CHESS, "1.0.0"));

        // The line breaks in the middle.
        shelf.puts("big", "1.0.0", json!({}), 3_000_000);
        shelf.does(&json!({ "breaks_after": 1_000_000 }));
        let mut tries = 0;
        while library.fetch("game/big", far).await.is_err() {
            tries += 1;
            assert!(tries < 3, "it goes on from there");
        }
        let big = library.take("game/big").unwrap().0;
        assert_eq!(size(&big.folder.unwrap()), 3_000_000);

        // The newest is taken back.
        shelf.puts("chess", "2.0.0", needs(), 7_000);
        assert!(library.fetch(CHESS, far).await.is_ok());
        let folder_of = |library: &Library| library.take(CHESS).unwrap().0.folder.unwrap();
        assert_eq!(size(&folder_of(&library)), 7_000);
        shelf.does(&json!({ "back": CHESS }));
        assert!(library.fetch(CHESS, far).await.is_ok());
        assert_eq!(size(&folder_of(&library)), 6_000);

        // What is here works without Astral, and what isn't says why.
        shelf.does(&json!({ "do": "stop" }));
        assert!(matches!(library.fetch(CHESS, far).await, Ok(false)));
        assert_eq!(size(&folder_of(&library)), 6_000);
        let not = library.fetch("game/never", far).await.err().unwrap();
        assert!(!not.why.is_empty());
        shelf.does(&json!({ "do": "start" }));
        assert!(matches!(library.fetch(CHESS, far).await, Ok(true)));

        // The land under the weather map.
        let outlines = std::env::var("OUTLINES").unwrap();
        let version = json!({ "put": outlines, "thing": crate::outlines::THING,
                              "version": "1.0.0", "bombers": VERSION });
        shelf.does(&version);
        assert!(library.fetch(crate::outlines::THING, far).await.is_ok());
        let land = library
            .take(crate::outlines::THING)
            .unwrap()
            .0
            .folder
            .unwrap();
        let land = fs::read(Path::new(&land).join(crate::outlines::FILE)).unwrap();
        let munich = crate::outlines::Within {
            north: 50.0,
            south: 46.0,
            west: 9.0,
            east: 14.0,
        };
        assert!(!crate::outlines::within(&land, munich).is_empty());
    }
}
