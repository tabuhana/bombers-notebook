//! What is locked, what the PIN has opened, and how long to wait after a wrong one.

use std::collections::BTreeSet;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use shared::{Locking, Secret};
use tokio::sync::mpsc::UnboundedSender;

use crate::confirm;
use crate::pin;
use crate::room::News;
use crate::store::Store;

/// In milliseconds. After the first wrong one, and twice as long after each that follows.
const FIRST_WAIT: u64 = 1000;
const LONGEST_WAIT: u64 = 60 * 60 * 1000;

pub const NO_PIN: &str = "Make a PIN first, under What is locked";

pub struct Lock {
    store: Store,
    say: UnboundedSender<News>,
    kept: Option<Kept>,
    open: BTreeSet<String>,
    /// The PC's clock can be set forward, and this can't. What is kept is for after a restart.
    waits: Option<Instant>,
    /// Many at once would all count as the first.
    is_trying: bool,
    is_the_user: fn() -> Result<(), String>,
}

/// In Windows' password store, so nobody changes it by hand in a file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    pin: String,
    locked: BTreeSet<String>,
    /// Wrong ones since the last right one.
    tries: u32,
    next_try: u64,
}

/// What came of a try.
pub struct Tried {
    to: Locking,
    /// With what to keep of a new PIN.
    end: Result<Option<String>, Not>,
}

#[derive(Debug)]
enum Not {
    Wrong,
    Because(String),
}

enum Check {
    /// There is no PIN yet.
    Nothing,
    Pin(Secret, String),
    Windows(fn() -> Result<(), String>),
}

impl Lock {
    pub fn open(store: Store, say: UnboundedSender<News>) -> Result<Self> {
        Ok(Self {
            kept: store.lock()?,
            store,
            say,
            open: BTreeSet::new(),
            waits: None,
            is_trying: false,
            is_the_user: confirm::it_is_the_user,
        })
    }

    /// For everyone to know.
    pub fn shown(&self) -> shared::Lock {
        let Some(kept) = &self.kept else {
            return shared::Lock::default();
        };
        // It counts as wrong until it turns out to be right.
        let waits = kept.next_try > 0 && !self.is_trying;
        shared::Lock {
            is_made: true,
            locked: kept.locked.clone(),
            open: self.open.clone(),
            next_try: waits.then_some(kept.next_try),
        }
    }

    pub fn has(&self, id: &str) -> bool {
        let kept = self.kept.as_ref();
        kept.is_some_and(|kept| kept.locked.contains(id))
    }

    /// False without a PIN.
    pub fn close(&mut self) -> bool {
        self.open.clear();
        self.kept.is_some()
    }

    /// The PIN is slow on purpose, so what comes of it is told by `News::Tried`.
    pub fn ask(&mut self, id: u64, n: u64, pin: Option<Secret>, to: Locking) -> Result<(), String> {
        if self.is_trying {
            return Err("One try at a time".into());
        }
        if let Locking::NewPin(new) | Locking::Forgotten(new) = &to
            && new.reveal().chars().count() < pin::LEAST
        {
            return Err(format!("Use at least {} characters", pin::LEAST));
        }
        let left = self.left();
        let check = match (&mut self.kept, &to) {
            (None, Locking::NewPin(_)) => Check::Nothing,
            (None, _) => return Err(NO_PIN.into()),
            (Some(_), Locking::Forgotten(_)) => Check::Windows(self.is_the_user),
            (Some(kept), _) => {
                let pin = pin.ok_or("Type your PIN first")?;
                if left > 0 {
                    return Err(again(left));
                }
                // Kept before it is tried, or stopping Bombers in between makes it free.
                let mut counted = kept.clone();
                let wait = counted.count(now());
                keep(&self.store, &counted)?;
                *kept = counted;
                self.waits = Some(Instant::now() + Duration::from_millis(wait));
                Check::Pin(pin, kept.pin.clone())
            }
        };
        self.is_trying = true;
        let say = self.say.clone();
        std::thread::spawn(move || {
            let end = check.run(&to);
            let _ = say.send(News::Tried(id, n, Tried { to, end }));
        });
        Ok(())
    }

    /// Nothing opens for somebody who has left.
    pub fn tried(&mut self, tried: Tried, is_here: bool) -> Result<(), String> {
        self.is_trying = false;
        let new = match tried.end {
            Ok(new) => new,
            Err(Not::Because(why)) => return Err(why),
            Err(Not::Wrong) => {
                return Err(format!("That isn't your PIN. {}", again(self.left())));
            }
        };
        if !is_here {
            return Ok(());
        }
        if tried.to == Locking::Off {
            self.store.forget_lock().map_err(|why| why.to_string())?;
            (self.kept, self.waits) = (None, None);
            self.open.clear();
            return Ok(());
        }
        let mut kept = self.kept.clone().unwrap_or_default();
        (kept.tries, kept.next_try) = (0, 0);
        if let Some(new) = new {
            kept.pin = new;
        }
        let mut opens = None;
        match tried.to {
            Locking::These(these) => kept.locked = these,
            Locking::Open(id) => opens = Some(id),
            _ => {}
        }
        keep(&self.store, &kept)?;
        self.open.extend(opens);
        self.open.retain(|id| kept.locked.contains(id));
        (self.kept, self.waits) = (Some(kept), None);
        Ok(())
    }

    fn left(&mut self) -> u64 {
        match self.waits {
            Some(until) => millis(until.saturating_duration_since(Instant::now())),
            None => self.kept.as_mut().map_or(0, |kept| kept.left(now())),
        }
    }
}

fn keep(store: &Store, kept: &Kept) -> Result<(), String> {
    store.keep_lock(kept).map_err(|why| why.to_string())
}

impl Kept {
    fn count(&mut self, now: u64) -> u64 {
        let wait = (FIRST_WAIT << self.tries.min(20)).min(LONGEST_WAIT);
        self.tries = self.tries.saturating_add(1);
        self.next_try = now + wait;
        wait
    }

    // A clock that is set back must not make it years.
    fn left(&mut self, now: u64) -> u64 {
        self.next_try = self.next_try.min(now + LONGEST_WAIT);
        self.next_try.saturating_sub(now)
    }
}

impl Check {
    fn run(self, to: &Locking) -> Result<Option<String>, Not> {
        match self {
            Self::Nothing => {}
            Self::Windows(is_the_user) => is_the_user().map_err(Not::Because)?,
            Self::Pin(pin, made) => {
                if !pin::is(&pin, &made).map_err(Not::Because)? {
                    return Err(Not::Wrong);
                }
            }
        }
        match to {
            Locking::NewPin(new) | Locking::Forgotten(new) => {
                pin::made(new).map(Some).map_err(Not::Because)
            }
            _ => Ok(None),
        }
    }
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    millis(since.unwrap_or(Duration::ZERO))
}

fn millis(long: Duration) -> u64 {
    u64::try_from(long.as_millis()).unwrap_or(u64::MAX / 2)
}

fn again(left: u64) -> String {
    let long = match left.div_ceil(1000) {
        0 => return "Try again".into(),
        1 => "1 second".to_owned(),
        seconds @ ..=90 => format!("{seconds} seconds"),
        seconds => format!("{} minutes", seconds.div_ceil(60)),
    };
    format!("Try again in {long}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::{EVERYTHING, Home};
    use tempfile::TempDir;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    struct Pc {
        folder: TempDir,
        lock: Lock,
        news: UnboundedReceiver<News>,
    }

    impl Drop for Pc {
        fn drop(&mut self) {
            // Nothing stays in Windows' store, whatever went wrong.
            let _ = self.lock.store.forget_lock();
        }
    }

    impl Pc {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let (lock, news) = opened(&folder);
            Self { folder, lock, news }
        }

        fn starts_again(&mut self) {
            (self.lock, self.news) = opened(&self.folder);
        }

        fn does(&mut self, pin: &str, to: Locking) -> Result<(), String> {
            self.does_for(pin, to, true)
        }

        fn does_for(&mut self, pin: &str, to: Locking, is_here: bool) -> Result<(), String> {
            let pin = (!pin.is_empty()).then(|| Secret::new(pin));
            self.lock.ask(1, 1, pin, to)?;
            match self.news.blocking_recv() {
                Some(News::Tried(1, 1, tried)) => self.lock.tried(tried, is_here),
                _ => panic!("it says what came of it"),
            }
        }

        fn has_waited(&mut self) {
            self.sets_the_clock_forward();
            self.lock.waits = None;
        }

        fn sets_the_clock_forward(&mut self) {
            self.lock.kept.as_mut().unwrap().next_try = 0;
        }

        fn shows(&self, section: &str) -> bool {
            self.lock.shown().shows(section)
        }
    }

    // As a test it never gets to Windows' own question.
    fn opened(folder: &TempDir) -> (Lock, UnboundedReceiver<News>) {
        let home = Home::new(folder.path().into()).unwrap();
        let (say, news) = unbounded_channel();
        let mut lock = Lock::open(Store::new(&home), say).unwrap();
        lock.is_the_user = || Err("Windows says no".into());
        (lock, news)
    }

    fn new(pin: &str) -> Locking {
        Locking::NewPin(Secret::new(pin))
    }

    fn these(ids: &[&str]) -> Locking {
        Locking::These(ids.iter().map(|id| (*id).to_owned()).collect())
    }

    fn open(id: &str) -> Locking {
        Locking::Open(id.into())
    }

    #[test]
    fn nothing_is_locked_until_the_user_locks_it_and_each_opens_alone() {
        let mut pc = Pc::new();
        assert_eq!(pc.lock.shown(), shared::Lock::default());
        assert!(!pc.lock.close());
        assert_eq!(pc.does("", these(&["moods"])), Err(NO_PIN.into()));
        assert!(pc.does("", new("735")).unwrap_err().contains("at least 4"));
        assert_eq!(pc.does("", new("7351")), Ok(()));
        assert!(pc.shows("moods"));

        assert!(pc.does("", these(&["moods"])).is_err());
        assert_eq!(pc.does("7351", these(&["moods", "notebook"])), Ok(()));
        assert!(!pc.shows("moods") && !pc.shows("notebook") && pc.shows("weather"));
        assert_eq!(pc.does("7351", open("moods")), Ok(()));
        assert!(pc.shows("moods") && !pc.shows("notebook"));

        // What is locked now closes, and what was open stays so.
        assert_eq!(pc.does("7351", these(&["moods", EVERYTHING])), Ok(()));
        assert!(!pc.lock.shown().shows_anything() && !pc.shows("moods"));
        assert_eq!(pc.does("7351", open(EVERYTHING)), Ok(()));
        assert!(pc.shows("moods") && pc.shows("notebook"));
        assert!(pc.lock.close());
        assert!(!pc.lock.shown().shows_anything());

        // Opened for somebody who is gone, it would stay open for the next.
        assert_eq!(pc.does_for("7351", open(EVERYTHING), false), Ok(()));
        assert!(!pc.lock.shown().shows_anything());
        pc.has_waited();

        assert!(pc.does("0000", Locking::Off).is_err());
        pc.has_waited();
        assert_eq!(pc.does("7351", Locking::Off), Ok(()));
        pc.starts_again();
        assert_eq!(pc.lock.shown(), shared::Lock::default());
    }

    #[test]
    fn a_wrong_pin_makes_the_next_try_wait_also_after_starting_again() {
        let mut pc = Pc::new();
        assert_eq!(pc.does("", new("7351")), Ok(()));
        assert_eq!(pc.does("7351", these(&["moods"])), Ok(()));
        assert_eq!(pc.lock.shown().next_try, None);
        for _ in 0..4 {
            pc.has_waited();
            let why = pc.does("1111", open("moods")).unwrap_err();
            assert!(why.starts_with("That isn't your PIN"), "{why}");
        }
        let next_try = pc.lock.kept.as_ref().unwrap().next_try;
        pc.sets_the_clock_forward();
        let why = pc.does("7351", open("moods")).unwrap_err();
        assert!(why.starts_with("Try again in"), "{why}");
        pc.lock.kept.as_mut().unwrap().next_try = next_try;
        pc.starts_again();
        assert!(pc.lock.shown().next_try.is_some());
        // The right one has to wait as well.
        let why = pc.does("7351", open("moods")).unwrap_err();
        assert!(why.starts_with("Try again in"), "{why}");
        assert!(!pc.shows("moods"));

        pc.has_waited();
        assert_eq!(pc.does("7351", open("moods")), Ok(()));
        assert!(pc.shows("moods") && pc.lock.shown().next_try.is_none());
        assert_eq!(pc.lock.kept.as_ref().unwrap().tries, 0);
    }

    #[test]
    fn each_wait_is_longer_up_to_an_hour() {
        let mut kept = Kept::default();
        let mut waits = Vec::new();
        for _ in 0..40 {
            kept.count(5000);
            waits.push(kept.left(5000) / 1000);
        }
        assert_eq!(waits[..6], [1, 2, 4, 8, 16, 32]);
        assert_eq!(waits[12..], [3600; 28]);
        // The clock was years ahead.
        kept.next_try = u64::MAX / 2;
        assert_eq!(kept.left(5000), LONGEST_WAIT);
        assert_eq!(kept.left(5000 + LONGEST_WAIT), 0);
        assert_eq!(again(1), "Try again in 1 second");
        assert_eq!(again(61_000), "Try again in 61 seconds");
        assert_eq!(again(LONGEST_WAIT), "Try again in 60 minutes");
    }

    #[test]
    fn a_forgotten_pin_is_changed_once_windows_knows_the_user() {
        let mut pc = Pc::new();
        assert_eq!(pc.does("", new("7351")), Ok(()));
        assert_eq!(pc.does("7351", these(&["moods"])), Ok(()));
        let forgotten = || Locking::Forgotten(Secret::new("a new one"));
        assert_eq!(pc.does("", forgotten()), Err("Windows says no".into()));
        assert_eq!(pc.does("7351", open("moods")), Ok(()));
        pc.lock.close();

        pc.lock.is_the_user = || Ok(());
        assert_eq!(pc.does("", forgotten()), Ok(()));
        // It opens nothing by itself.
        assert!(!pc.shows("moods"));
        assert!(pc.does("7351", open("moods")).is_err());
        pc.has_waited();
        assert_eq!(pc.does("a new one", open("moods")), Ok(()));
    }
}
