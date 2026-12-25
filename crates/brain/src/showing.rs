//! What everyone has on the screen of the parts, the music, the weather and this PC. Only what somebody
//! looks at is kept up.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use shared::see::{See, Seen, Town};
use shared::{Home, Lock, Tell};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::AbortHandle;
use tokio::time::{MissedTickBehavior, interval};

use crate::library::Library;
use crate::music::{BARS, Pipe, Spectrum};
use crate::notes::Notes;
use crate::room::News;
use crate::{monitor, weather, weather_map};

pub struct Showing {
    say: UnboundedSender<News>,
    weather: PathBuf,
    home: PathBuf,
    music: Arc<Pipe>,
    notes: Notes,
    library: Arc<Library>,
    /// By who looks.
    sees: BTreeMap<u64, BTreeSet<See>>,
    running: BTreeMap<See, Running>,
    /// The last there was of what is running.
    known: BTreeMap<See, Seen>,
    lock: Lock,
    pretend: Option<Pretend>,
}

/// It ends when it is dropped.
enum Running {
    Monitor(#[expect(dead_code, reason = "it is only kept")] monitor::Watch),
    Task(AbortHandle),
    /// The room tells it, from the player, the clock or the games.
    Room,
    /// The notes tell it, from their own thread.
    Notes,
    Pretend,
}

/// Answers from a file, so that a test needs no internet, makes no sound and always sees the
/// same. Never in the user's own folder.
struct Pretend(Result<BTreeMap<See, Seen>, String>);

const PRETEND: &str = "pretend.json";
/// Between two pictures of the music.
const PICTURE: Duration = Duration::from_millis(33);

#[derive(Deserialize)]
struct Pretended {
    see: See,
    seen: Seen,
}

impl Pretend {
    fn read(folder: &Path) -> Option<Self> {
        let said = std::fs::read_to_string(folder.join(PRETEND)).ok()?;
        let said: serde_json::Result<Vec<Pretended>> = serde_json::from_str(&said);
        let said = said.map(|all| all.into_iter().map(|one| (one.see, one.seen)).collect());
        Some(Self(
            said.map_err(|why| format!("{PRETEND} can't be read: {why}")),
        ))
    }

    fn of(&self, see: &See) -> Seen {
        match &self.0 {
            Ok(all) => all.get(see).cloned().unwrap_or_else(|| {
                Seen::Trouble(format!("{PRETEND} has nothing for {}", see.section()))
            }),
            Err(why) => Seen::Trouble(why.clone()),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Self::Task(task) = self {
            task.abort();
        }
    }
}

impl Showing {
    pub fn new(home: &Home, say: UnboundedSender<News>, lock: Lock, music: Arc<Pipe>) -> Self {
        Self {
            weather: weather::file(&home.folder),
            home: home.folder.clone(),
            music,
            notes: Notes::new(home, say.clone(), lock.clone()),
            library: Arc::new(Library::open(home)),
            say,
            sees: BTreeMap::new(),
            running: BTreeMap::new(),
            known: BTreeMap::new(),
            lock,
            pretend: (!home.is_the_usual())
                .then(|| Pretend::read(&home.folder))
                .flatten(),
        }
    }

    /// All that this one looks at, in place of before. Gives what it can be told already.
    pub fn said(&mut self, id: u64, sees: Vec<See>) -> Vec<Tell> {
        let sees: BTreeSet<See> = sees.into_iter().collect();
        let before = self.sees.insert(id, sees.clone()).unwrap_or_default();
        self.keep_up();
        let new = sees.difference(&before);
        new.filter_map(|see| Some(tell(see, self.now(see)?)))
            .collect()
    }

    pub fn left(&mut self, id: u64) {
        self.sees.remove(&id);
        self.keep_up();
    }

    /// Gives what to tell, and to whom.
    pub fn heard(&mut self, see: See, seen: Seen) -> Vec<(u64, Tell)> {
        // The last words of one that was just stopped.
        if !self.running.contains_key(&see) {
            return Vec::new();
        }
        self.known.insert(see.clone(), seen);
        self.for_everyone([&see])
    }

    pub fn notes(&self) -> &Notes {
        &self.notes
    }

    /// Whether somebody looks at something the room has to tell. `is_new` when it has changed.
    pub fn asks(&self, see: &See, is_new: bool) -> bool {
        let is_rooms = matches!(self.running.get(see), Some(Running::Room));
        is_rooms && (is_new || !self.known.contains_key(see))
    }

    /// What was closed is hidden, and what was opened comes.
    pub fn lock(&mut self, lock: Lock) -> Vec<(u64, Tell)> {
        self.notes.lock(lock.clone());
        let before = std::mem::replace(&mut self.lock, lock);
        self.keep_up();
        let all: BTreeSet<See> = self.sees.values().flatten().cloned().collect();
        let changed = all.iter().filter(|see| {
            let section = see.section();
            before.shows(section) != self.lock.shows(section)
        });
        self.for_everyone(changed)
    }

    /// Unless there is one.
    pub fn pick_first(&mut self, town: Town) -> Result<(), String> {
        if self.weather.exists() {
            return Ok(());
        }
        self.pick(town)
    }

    pub fn pick(&mut self, town: Town) -> Result<(), String> {
        weather::pick(&self.weather, town)?;
        for see in [See::Weather, See::WeatherMap] {
            self.running.remove(&see);
            self.known.remove(&see);
        }
        self.keep_up();
        Ok(())
    }

    fn for_everyone<'a>(&self, sees: impl IntoIterator<Item = &'a See>) -> Vec<(u64, Tell)> {
        let mut told = Vec::new();
        for see in sees {
            let Some(seen) = self.now(see) else {
                continue;
            };
            let who = self.sees.iter().filter(|(_, sees)| sees.contains(see));
            told.extend(who.map(|(id, _)| (*id, tell(see, seen.clone()))));
        }
        told
    }

    fn now(&self, see: &See) -> Option<Seen> {
        if !self.lock.shows(see.section()) {
            return Some(Seen::Locked);
        }
        self.known.get(see).cloned()
    }

    fn keep_up(&mut self) {
        let wanted: BTreeSet<See> = self.sees.values().flatten().cloned().collect();
        let is_wanted = |see: &See| wanted.contains(see) && self.lock.shows(see.section());
        let before = self.of_notes();
        self.running.retain(|see, _| is_wanted(see));
        let new: Vec<&See> = wanted
            .iter()
            .filter(|see| is_wanted(see) && !self.running.contains_key(see))
            .collect();
        for see in new {
            let running = self.run(see);
            self.running.insert(see.clone(), running);
        }
        self.known.retain(|see, _| self.running.contains_key(see));
        let notes = self.of_notes();
        if notes != before {
            self.notes.look(notes);
        }
    }

    fn of_notes(&self) -> BTreeSet<See> {
        let running = self.running.iter();
        let notes = running.filter(|(_, running)| matches!(running, Running::Notes));
        notes.map(|(see, _)| see.clone()).collect()
    }

    fn run(&self, see: &See) -> Running {
        let (say, of) = (self.say.clone(), see.clone());
        let say = move |seen| drop(say.send(News::Seen(of.clone(), Box::new(seen))));
        if let Some(pretend) = &self.pretend {
            say(pretend.of(see));
            return Running::Pretend;
        }
        let task = match see {
            See::Monitor => {
                let say = move |looked: anyhow::Result<_>| {
                    say(looked.map_or_else(|why| Seen::Trouble(format!("{why:#}")), Seen::Monitor));
                };
                return Running::Monitor(monitor::watch(say));
            }
            See::Weather => {
                let file = self.weather.clone();
                tokio::spawn(async move {
                    let say = |found: Result<_, _>| {
                        say(found.map_or_else(Seen::Trouble, Seen::Weather));
                    };
                    weather::keep_up(file, say).await;
                })
            }
            See::WeatherMap => {
                let (home, library) = (self.home.clone(), self.library.clone());
                tokio::spawn(async move {
                    let say = |found: Result<_, _>| {
                        say(found.map_or_else(Seen::Trouble, Seen::WeatherMap));
                    };
                    weather_map::keep_up(home, &library, say).await;
                })
            }
            See::Fetched { thing } => {
                let (thing, library) = (thing.clone(), self.library.clone());
                tokio::spawn(async move {
                    library
                        .keep_up(&thing, |fetched| say(Seen::Fetched(fetched)))
                        .await;
                })
            }
            See::Towns { words } => {
                let words = words.clone();
                tokio::spawn(async move {
                    let found = weather::towns(&words).await;
                    say(found.map_or_else(Seen::Trouble, Seen::Towns));
                })
            }
            See::Music | See::Songs | See::Stations | See::Clock | See::Played => {
                return Running::Room;
            }
            See::Calendar { .. }
            | See::Food { .. }
            | See::Workouts { .. }
            | See::Habits { .. }
            | See::Moods { .. }
            | See::Money { .. }
            | See::Pages
            | See::Page { .. }
            | See::Found { .. }
            | See::Meant { .. } => return Running::Notes,
            See::Spectrum => {
                let music = self.music.clone();
                tokio::spawn(async move {
                    say(Seen::Spectrum(vec![0.0; BARS]));
                    let mut spectrum = Spectrum::default();
                    let mut next = interval(PICTURE);
                    next.set_missed_tick_behavior(MissedTickBehavior::Skip);
                    loop {
                        next.tick().await;
                        if let Some(bars) = spectrum.look(&music.last()) {
                            say(Seen::Spectrum(bars));
                        }
                    }
                })
            }
        };
        Running::Task(task.abort_handle())
    }
}

fn tell(see: &See, seen: Seen) -> Tell {
    Tell::Seen {
        see: see.clone(),
        seen: Box::new(seen),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    fn showing() -> (Showing, UnboundedReceiver<News>, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let (say, hears) = unbounded_channel();
        let home = Home::new(folder.path().into()).unwrap();
        let showing = Showing::new(&home, say, Lock::default(), Arc::default());
        (showing, hears, folder)
    }

    /// The notes have their own to say meanwhile.
    async fn next_seen(hears: &mut UnboundedReceiver<News>) -> (See, Seen) {
        loop {
            if let News::Seen(see, seen) = hears.recv().await.unwrap() {
                return (see, *seen);
            }
        }
    }

    fn weather_locked() -> Lock {
        Lock {
            is_made: true,
            locked: ["weather".to_owned()].into(),
            ..Lock::default()
        }
    }

    fn trouble() -> Seen {
        Seen::Trouble("none".into())
    }

    #[tokio::test]
    async fn it_runs_once_for_everyone_and_only_while_somebody_looks() {
        let (mut showing, _hears, _folder) = showing();
        assert!(showing.said(1, vec![See::Weather]).is_empty());
        assert_eq!(showing.heard(See::Weather, trouble()).len(), 1);
        // Whoever comes later is told what there is.
        let told = showing.said(2, vec![See::Weather]);
        assert_eq!(told, [tell(&See::Weather, trouble())]);
        assert_eq!(showing.heard(See::Weather, trouble()).len(), 2);
        assert_eq!(showing.running.len(), 1);
        assert!(showing.said(1, Vec::new()).is_empty());
        assert_eq!(showing.running.len(), 1);
        showing.left(2);
        assert!(showing.running.is_empty() && showing.known.is_empty());
        assert!(showing.heard(See::Weather, trouble()).is_empty());
    }

    #[tokio::test]
    async fn what_is_locked_says_only_that_and_stops() {
        let (mut showing, _hears, _folder) = showing();
        showing.said(1, vec![See::Weather]);
        showing.heard(See::Weather, trouble());
        let told = showing.lock(weather_locked());
        assert_eq!(told, [(1, tell(&See::Weather, Seen::Locked))]);
        assert!(showing.running.is_empty() && showing.known.is_empty());
        let told = showing.said(2, vec![See::Weather]);
        assert_eq!(told, [tell(&See::Weather, Seen::Locked)]);
        // It comes again with the next thing that is known.
        assert!(showing.lock(Lock::default()).is_empty());
        assert_eq!(showing.heard(See::Weather, trouble()).len(), 2);
    }

    #[tokio::test]
    async fn without_a_town_it_says_to_pick_one_and_asks_nobody() {
        let (mut showing, mut hears, _folder) = showing();
        showing.said(1, vec![See::Weather]);
        let (see, seen) = next_seen(&mut hears).await;
        assert_eq!(see, See::Weather);
        assert!(matches!(seen, Seen::Trouble(why) if why.starts_with("Pick a place")));
    }

    #[tokio::test]
    async fn a_test_can_say_what_there_is_to_see() {
        let folder = tempfile::tempdir().unwrap();
        let said = r#"[{"see": "spectrum", "seen": {"spectrum": [0.5, 1.0]}}]"#;
        std::fs::write(folder.path().join(PRETEND), said).unwrap();
        let (say, mut hears) = unbounded_channel();
        let home = Home::new(folder.path().into()).unwrap();
        let mut showing = Showing::new(&home, say, Lock::default(), Arc::default());
        showing.said(1, vec![See::Spectrum, See::Monitor]);
        let mut seen = Vec::new();
        for _ in 0..2 {
            seen.push(next_seen(&mut hears).await.1);
        }
        assert!(seen.contains(&Seen::Spectrum(vec![0.5, 1.0])));
        assert!(seen.iter().any(|one| matches!(one, Seen::Trouble(_))));
    }
}
