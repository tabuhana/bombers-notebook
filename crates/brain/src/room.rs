//! Everyone who is talking to the brain, and what it does for them.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::future::pending;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use jiff::Timestamp;
use shared::parts::{CLOCK, NOTEBOOK, Notice, Timing, Unit, Write};
use shared::see::{See, Seen};
use shared::{
    Ask, By, Choice, Chosen, Do, EVERYTHING, GAMES, Home, Key, Locking, Look, Mixer, NewAi, OPEN,
    Press, Question, SAME, SPEAKS, Secret, Sound, State, Tell, Theme, Thing, VERSION, WEB, Wrong,
};
use tokio::process::Child;
use tokio::sync::mpsc::UnboundedSender;

use crate::answers::{Answers, Found};
use crate::apps::{self, Apps};
use crate::asker::Asker;
use crate::bell::Bell;
use crate::clock::Clock;
use crate::list::{
    DISCONNECT, FOCUS, Here, LOCK, LOCKS, NEXT, PLAY_PAUSE, PREVIOUS, QUIT, START, TIMER, list,
};
use crate::lock::{Lock, NO_PIN, Tried};
use crate::mixer::{Pressed, Sounds};
use crate::music::{MUSIC, Player, Word};
use crate::notes;
use crate::play_key::Playing;
use crate::played::Games;
use crate::region::Region;
use crate::settings::{self, Kind, Settings};
use crate::showing::Showing;
use crate::startup::Startup;
use crate::store::Store;
use crate::{keys, open, speakers, themes};

pub enum News {
    /// With which of Bombers' own programs it is, if it is one.
    Came(u64, UnboundedSender<Tell>, Option<Asker>),
    Said(u64, Ask),
    Left(u64),
    /// What there was at the address of an AI that somebody is connecting.
    Found(u64, u64, Result<Box<Found>, String>),
    /// An AI said the last of it.
    Answered(u64, u64, Option<String>),
    /// Somebody's PIN was looked at.
    Tried(u64, u64, Tried),
    /// There is something new of what somebody has on the screen.
    Seen(See, Box<Seen>),
    /// From the music player's own threads.
    Music(Word),
    Notes(notes::Word),
    /// From Link's program.
    Apps(apps::Word),
    /// Something in the themes folder changed.
    Themes,
    /// Some were plugged in or out.
    Speakers,
    /// How it writes days, hours, units and money has changed.
    Windows(Region),
    /// By the keyboard.
    Press(Press),
    /// By the icon.
    Open,
    Quit,
}

pub struct Room {
    home: Home,
    folder: PathBuf,
    settings: Settings,
    themes: Vec<Theme>,
    theme_troubles: Vec<String>,
    sounds: Sounds,
    answers: Answers,
    speakers: Vec<Choice>,
    lock: Lock,
    showing: Showing,
    player: Player,
    clock: Clock,
    bell: Bell,
    games: Games,
    apps: Apps,
    /// What rang, for Windows to show.
    rang: Vec<Notice>,
    /// What came from the old Bombers, until there is a look to show it.
    came: Option<Notice>,
    /// What everyone knows of them.
    mixer: Mixer,
    known_lock: shared::Lock,
    who: BTreeMap<u64, Who>,
    /// The look last used is the one that does what is asked elsewhere.
    in_use: Option<u64>,
    /// What a look was told to do, and who is waiting to hear of it, with their number.
    waiting: BTreeMap<u64, (u64, u64)>,
    next: u64,
    /// Said once what changed is saved.
    done: Vec<(u64, u64, Option<String>)>,
    changed: bool,
    themes_changed: bool,
    speakers_changed: bool,
    startup: Option<Startup>,
    region: Region,
    /// Started, and not here yet.
    window: Option<Child>,
    /// What nobody is there to hear.
    notice: Trouble,
    is_quitting: bool,
}

struct Who {
    tell: UnboundedSender<Tell>,
    asker: Option<Asker>,
    /// Knows everything so far. Before that, news of a change would come first.
    is_greeted: bool,
    look: Option<Look>,
}

type Trouble = Option<String>;

const NEWER: &str = "A newer Bombers is already open";
const OLDER: &str = "An older Bombers is still running. Open the new one, and it makes room";
/// Nobody who connects has this number.
const PLAYER: u64 = 0;
const LOCKED: &str = "That is locked";
/// What can be done all the same while it is, since it shows nothing.
const WHILE_LOCKED: &[&str] = &[
    LOCK,
    QUIT,
    PLAY_PAUSE,
    NEXT,
    PREVIOUS,
    settings::VOLUME,
    settings::MUTE,
    settings::SPEAKERS,
];
const ONLY_THE_USER: &str = "Only you can do that, in Bombers' own window";

impl Room {
    pub fn open(home: &Home, say: UnboundedSender<News>) -> Result<Self> {
        let folder = home.folder.join("themes");
        let (themes, theme_troubles) = themes::all(&folder);
        let lock = Lock::open(Store::new(home), say.clone())?;
        let player = Player::new(home, say.clone());
        let settings = Settings::open(&home.folder)?;
        let mut room = Self {
            showing: Showing::new(home, say.clone(), lock.shown(), player.pipe()),
            player,
            clock: Clock::new(home, settings.lengths()),
            bell: Bell::new(home),
            games: Games::new(home),
            apps: Apps::new(home, say.clone()),
            rang: Vec::new(),
            came: None,
            settings,
            home: home.clone(),
            folder,
            themes,
            theme_troubles,
            sounds: Sounds::default(),
            lock,
            known_lock: shared::Lock::default(),
            answers: Answers::new(home, say),
            speakers: speakers::all(),
            mixer: Mixer::default(),
            who: BTreeMap::new(),
            in_use: None,
            waiting: BTreeMap::new(),
            next: 0,
            done: Vec::new(),
            changed: false,
            themes_changed: false,
            speakers_changed: false,
            startup: Startup::of(home)?,
            region: Region::of(home),
            window: None,
            notice: None,
            is_quitting: false,
        };
        room.meet_windows();
        room.showing.notes().coin(room.region.coin.clone());
        room.weigh(&room.chosen());
        room.known_lock = room.lock.shown();
        room.mixer = room.mix();
        Ok(room)
    }

    // The program can have moved since, or been turned off in Windows' own settings.
    fn meet_windows(&mut self) {
        let is_on = self.settings.is_on(settings::STARTUP);
        let Some(startup) = self.startup.as_ref().filter(|_| is_on) else {
            return;
        };
        if startup.is_off_in_windows() {
            self.settings.turn_off(settings::STARTUP);
            self.changed = true;
        } else {
            self.notice = startup.turn_on().err().map(|why| format!("{why:#}"));
        }
    }

    pub fn themes_folder(&self) -> &Path {
        &self.folder
    }

    pub fn has_icon(&self) -> bool {
        self.settings.is_on(settings::BACKGROUND)
    }

    /// For the play key. Only the user's own Bombers takes it.
    pub fn playing(&self) -> Option<Playing> {
        let mut playing = self.sounds.playing()?.clone();
        if !self.lock.shown().shows_sound(&playing) {
            hide(&mut playing);
        }
        self.home.is_the_usual().then(|| Playing::of(&playing))
    }

    /// Whether there is a reason to stay on.
    pub fn is_needed(&mut self) -> bool {
        // A timer rings, whatever the user chose for the rest.
        !self.who.is_empty()
            || self.has_icon()
            || self.clock.is_running()
            || self.is_window_coming()
    }

    pub fn is_quitting(&self) -> bool {
        self.is_quitting
    }

    pub fn is_off(&self) -> bool {
        self.is_quitting && !self.has_look()
    }

    pub fn notice(&mut self) -> Trouble {
        self.notice.take()
    }

    pub fn rings_at(&self) -> Option<Timestamp> {
        self.clock.next(Timestamp::now())
    }

    /// What rang since the last time. In a test nobody has asked to hear of it.
    pub fn rang(&mut self) -> Vec<Notice> {
        let rang = std::mem::take(&mut self.rang);
        if self.home.is_the_usual() {
            rang
        } else {
            Vec::new()
        }
    }

    /// Everything that has to ring by now.
    pub fn ring(&mut self) {
        let mut due = self.clock.due(Timestamp::now());
        if due.is_empty() {
            return;
        }
        if !self.lock.shown().shows(CLOCK) {
            for notice in &mut due {
                notice.text = "Something in the clock, which is locked".into();
            }
        }
        if self.settings.is_on(settings::BELL) {
            self.bell.ring(self.mixer.main, self.speakers_here());
        }
        for notice in &due {
            let looks = self.who.iter().filter(|(_, who)| who.look.is_some());
            for (id, _) in looks {
                self.tell(*id, Tell::Notice(notice.clone()));
            }
        }
        self.rang.extend(due);
    }

    fn tell_what_came(&mut self) {
        let mut looks = self.who.iter().filter(|(_, who)| who.look.is_some());
        let look = looks.next().map(|(id, _)| *id);
        if let Some(id) = look
            && let Some(came) = self.came.take()
        {
            self.tell(id, Tell::Notice(came));
        }
    }

    fn has_look(&self) -> bool {
        self.who.values().any(|who| who.look.is_some())
    }

    fn is_window_coming(&mut self) -> bool {
        let window = self.window.as_mut();
        window.is_some_and(|window| matches!(window.try_wait(), Ok(None)))
    }

    /// When the window that was coming has stopped. Without one, never.
    pub async fn window_stops(&mut self) {
        match &mut self.window {
            Some(window) => drop(window.wait().await),
            None => pending().await,
        }
        self.window = None;
    }

    fn show(&mut self) -> Trouble {
        if let Some(look) = self.in_use {
            self.tell(look, Tell::Show);
            return None;
        }
        if self.is_window_coming() {
            return None;
        }
        match open::look(&self.home) {
            Ok(window) => {
                self.window = Some(window);
                None
            }
            Err(why) => Some(format!("{why:#}")),
        }
    }

    fn quit(&mut self) {
        self.is_quitting = true;
        self.player.pause();
        // It would only start the brain again.
        if let Some(mut coming) = self.window.take() {
            let _ = coming.start_kill();
        }
        self.tell_all(|_| Tell::Quit);
    }

    pub fn hear(&mut self, news: News) {
        match news {
            News::Came(id, tell, asker) => {
                let who = Who {
                    tell,
                    asker,
                    is_greeted: false,
                    look: None,
                };
                self.who.insert(id, who);
            }
            News::Said(id, ask) => {
                self.answer(id, ask);
                if self.who.get(&id).is_some_and(|who| who.look.is_some()) {
                    self.in_use = Some(id);
                }
            }
            News::Left(id) => self.leave(id),
            News::Found(id, n, found) => {
                let trouble = found.and_then(|found| self.connect(*found)).err();
                self.done.push((id, n, trouble));
            }
            News::Answered(id, n, trouble) => {
                if self.answers.has_ended(id, n) {
                    self.done.push((id, n, trouble));
                }
            }
            News::Tried(id, n, tried) => {
                let trouble = self.lock.tried(tried, self.who.contains_key(&id)).err();
                self.done.push((id, n, trouble));
            }
            News::Seen(see, seen) => {
                let told = self.showing.heard(see, *seen);
                self.tell_each(told);
            }
            News::Music(word) => {
                if let Some(((id, n), trouble)) = self.player.hear(word) {
                    self.done.push((id, n, trouble));
                }
            }
            News::Notes(notes::Word::Wrote((id, n), wrote)) => {
                let trouble = match wrote {
                    Ok(ids) => {
                        if !ids.is_empty() {
                            self.tell(id, Tell::Wrote { n, ids });
                        }
                        None
                    }
                    Err(why) => Some(why),
                };
                self.done.push((id, n, trouble));
            }
            News::Notes(notes::Word::OldSaves((id, n), saves)) => {
                if !saves.is_empty() {
                    self.tell(id, Tell::OldSaves { n, saves });
                }
                self.done.push((id, n, None));
            }
            News::Notes(notes::Word::Came(text)) => {
                self.came = Some(Notice {
                    section: NOTEBOOK.into(),
                    text,
                    at: Timestamp::now(),
                });
                self.tell_what_came();
            }
            News::Notes(notes::Word::Chose(chosen)) => {
                for (id, value) in chosen.settings {
                    if let Some(setting) = settings::find(id)
                        && !self.settings.is_chosen(id)
                    {
                        self.settings.choose(setting, &value);
                        self.changed = true;
                    }
                }
                if let Some(town) = chosen.town {
                    // It can still be picked by hand.
                    let _ = self.showing.pick_first(town);
                }
            }
            News::Notes(notes::Word::Times(reminders, places)) => {
                self.clock.times(reminders, places);
            }
            News::Apps(apps::Word::Here(all)) => {
                if self.apps.heard(all) {
                    self.tell_lists();
                }
            }
            News::Apps(apps::Word::Opened((id, n), trouble)) => self.done.push((id, n, trouble)),
            News::Themes => self.themes_changed = true,
            News::Speakers => self.speakers_changed = true,
            News::Windows(region) => self.follow(region),
            News::Press(press) => {
                let press = self.sounds.press(press);
                self.pass_press(press);
            }
            News::Open => self.notice = self.show(),
            News::Quit => self.quit(),
        }
    }

    /// Saves and tells everyone once, however much was said since the last time.
    pub fn settle(&mut self) {
        let mut unsaved = None;
        if std::mem::take(&mut self.themes_changed) {
            self.read_themes_again();
        }
        if std::mem::take(&mut self.speakers_changed) {
            let speakers = speakers::all();
            if speakers != self.speakers {
                self.speakers = speakers;
                self.tell_lists();
            }
        }
        if self.changed {
            match self.settings.save() {
                Ok(()) => self.changed = false,
                Err(why) => {
                    unsaved = Some(format!("It is changed, but couldn't be saved: {why:#}"))
                }
            }
            let chosen = self.chosen();
            self.weigh(&chosen);
            self.tell_all(|_| Tell::Chosen(chosen.clone()));
        }
        let lock = self.lock.shown();
        if lock != self.known_lock {
            self.known_lock = lock;
            self.tell_all(|_| Tell::Lock(self.known_lock.clone()));
            let told = self.showing.lock(self.known_lock.clone());
            self.tell_each(told);
        }
        // What was missed is heard as soon as it is known.
        self.ring();
        self.clock.lengths = self.settings.lengths();
        let is_new = self.clock.changed();
        if self.showing.asks(&See::Clock, is_new) {
            let told = self
                .showing
                .heard(See::Clock, Seen::Clock(self.clock.seen()));
            self.tell_each(told);
        }
        let is_new = self.games.are_open(self.sounds.games(), Timestamp::now());
        if self.showing.asks(&See::Played, is_new) {
            let told = self
                .showing
                .heard(See::Played, Seen::Played(self.games.seen()));
            self.tell_each(told);
        }
        // It never has others make way, so there is nobody to press for.
        self.sounds
            .said(PLAYER, self.player.sound().into_iter().collect());
        let mixer = self.mix();
        self.player.level(mixer.plays_at(MUSIC));
        let speakers = self.speakers_here().to_owned();
        self.player.speakers(&speakers);
        self.tell_music();
        if mixer != self.mixer {
            if heard(&mixer) != heard(&self.mixer) {
                self.tell_lists();
            }
            self.mixer = mixer;
            self.tell_all(|_| Tell::Mixer(self.mixer.clone()));
        }
        for (id, n, trouble) in std::mem::take(&mut self.done) {
            let trouble = trouble.or_else(|| unsaved.clone());
            self.tell(id, Tell::Done { n, trouble });
        }
    }

    fn answer(&mut self, id: u64, ask: Ask) {
        if let Some(n) = self.is_behind_the_lock(&ask) {
            return self.done.push((id, n, Some(LOCKED.into())));
        }
        let (n, trouble) = match ask {
            Ask::Hello {
                speaks,
                look,
                opens,
            } => return self.greet(id, speaks, look, opens),
            Ask::Done { n, trouble } => {
                if let Some((asker, n)) = self.waiting.remove(&n) {
                    self.done.push((asker, n, trouble));
                }
                return;
            }
            Ask::Sounds(sounds) => {
                let presses = self.sounds.said(id, sounds);
                return self.pass_presses(presses);
            }
            Ask::Sees(sees) => {
                for tell in self.showing.said(id, sees) {
                    self.tell(id, tell);
                }
                return;
            }
            Ask::Apps => return self.apps.read(),
            Ask::Tune { n, to } => match self.player.tune((id, n), to) {
                Some(trouble) => (n, trouble),
                None => return,
            },
            Ask::Write { n, all } => return self.showing.notes().write((id, n), all),
            Ask::TakeBack { n, again } => return self.showing.notes().take_back((id, n), again),
            Ask::OldSaves { n, game } => {
                return self.showing.notes().old_saves((id, n), game);
            }
            Ask::Time { n, to } => (n, self.clock.does(to, Timestamp::now())),
            Ask::WeatherAt { n, town } => (n, self.showing.pick(town).err()),
            Ask::Do { n, what } => match self.does(id, n, &what) {
                Some(trouble) => (n, trouble),
                None => return,
            },
            Ask::Key { n, what, key, from } => {
                (n, self.give_key(id, &what, key.as_ref(), from.as_ref()))
            }
            Ask::FirstKey { n, what, from } => (n, self.first_key(id, &what, from.as_ref())),
            Ask::FirstKeys { n } => {
                self.settings.first_keys();
                self.changed = true;
                (n, None)
            }
            Ask::Bar { n, bar } => (n, self.arrange_bar(id, bar)),
            Ask::Show { n } => (n, self.show()),
            Ask::Connect { n, ai } => match self.look_at(id, n, ai) {
                Ok(()) => return,
                Err(why) => (n, Some(why)),
            },
            Ask::Lock { n, pin, to } => match self.ask_lock(id, n, pin, to) {
                Ok(()) => return,
                Err(why) => (n, Some(why)),
            },
            Ask::Question { n, question } => match self.ask_ai(id, n, question) {
                Ok(()) => return,
                Err(why) => (n, Some(why)),
            },
            Ask::Stop { n } => {
                self.answers.stop(|who, of, _, _| (who, of) == (id, n));
                return self.tell_stopped();
            }
        };
        self.done.push((id, n, trouble));
    }

    fn greet(&mut self, id: u64, speaks: u32, look: Option<Look>, opens: Option<u32>) {
        let theirs = (speaks, opens.unwrap_or(VERSION));
        let why = match theirs.cmp(&(SPEAKS, VERSION)) {
            Ordering::Equal => None,
            Ordering::Less => Some(NEWER),
            Ordering::Greater if opens.is_none() => Some(OLDER),
            Ordering::Greater => {
                self.tell(id, Tell::Quit);
                return self.quit();
            }
        };
        if let Some(why) = why {
            return self.tell(id, Tell::Refused(why.into()));
        }
        let games = look.as_ref().map(|look| look.games.clone());
        if let Some(who) = self.who.get_mut(&id) {
            who.look = look;
            who.is_greeted = true;
        }
        if let Some(games) = games {
            self.in_use = Some(id);
            self.window = None;
            self.apps.read();
            self.showing.notes().games(games);
        }
        let state = State {
            list: self.list(id),
            chosen: self.chosen(),
            themes: self.themes.clone(),
            mixer: self.mixer.clone(),
            lock: self.known_lock.clone(),
        };
        self.tell(id, Tell::State(state));
        self.tell_what_came();
    }

    fn leave(&mut self, id: u64) {
        let left = self.who.remove(&id);
        if left.is_some_and(|who| who.asker == Some(Asker::Link)) {
            self.apps.read();
        }
        self.showing.left(id);
        self.answers.stop(|who, _, _, _| who == id);
        self.answers.stopped.retain(|(who, _)| *who != id);
        if self.in_use == Some(id) {
            let mut looks = self.who.iter().filter(|(_, who)| who.look.is_some());
            self.in_use = looks.next_back().map(|(id, _)| *id);
        }
        if self.in_use.is_none() {
            self.lock.close();
            // Without the background, closing the window closes all of it.
            if !self.has_icon() {
                self.player.pause();
            }
        }
        let left = self
            .waiting
            .extract_if(.., |_, (asker, _)| *asker == id || self.in_use.is_none());
        let why = "The window closed before it was done";
        let told = left.map(|(_, (asker, n))| (asker, n, Some(why.to_owned())));
        self.done.extend(told.filter(|(asker, ..)| *asker != id));
        let presses = self.sounds.left(id);
        self.pass_presses(presses);
    }

    /// None when it is answered later, by a look or once an app is open.
    fn does(&mut self, id: u64, n: u64, what: &Do) -> Option<Trouble> {
        let mut list = self.list(id);
        let mut named = what.clone().named(&list);
        if let Err(Wrong::NoChoice(_)) = named.check(&list)
            && self.read_themes_again()
        {
            list = self.list(id);
            named = what.clone().named(&list);
        }
        let what = &named;
        let thing = match what.check(&list) {
            Ok(thing) => thing,
            Err(why) => return Some(Some(why.to_string())),
        };
        if self.isnt_theirs(id, &what.id) {
            return Some(Some(ONLY_THE_USER.into()));
        }
        let app = what.with.as_deref().filter(|_| what.id == START);
        if app.is_some_and(|app| !self.lock.shown().shows(app)) {
            return Some(Some(LOCKED.into()));
        }
        // The window has no place for one that opens its own.
        let by = match app.is_some_and(|app| self.apps.has_own_window(app)) {
            true => By::Bombers,
            false => thing.by,
        };
        match by {
            By::Look => self.pass_on(id, n, what),
            By::Bombers if what.id == QUIT => {
                self.quit();
                Some(None)
            }
            By::Bombers if what.id == LOCK => {
                if self.lock.close() {
                    return Some(None);
                }
                // There is no PIN yet, so it opens where one is made.
                let makes = Do::new(LOCKS);
                match makes.check(&list) {
                    Ok(_) if self.in_use.is_some() => self.pass_on(id, n, &makes),
                    _ => Some(Some(NO_PIN.into())),
                }
            }
            By::Bombers if what.id == DISCONNECT => Some(
                self.disconnect(what.with.as_deref().unwrap_or_default())
                    .err(),
            ),
            By::Bombers if what.id == START => {
                self.apps.open((id, n), app.unwrap_or_default());
                None
            }
            By::Bombers if [FOCUS, TIMER].contains(&what.id.as_str()) => {
                if !self.lock.shown().shows(CLOCK) {
                    return Some(Some("The clock is locked".into()));
                }
                let now = Timestamp::now();
                let minutes = what.with.as_ref().and_then(|with| with.parse::<f64>().ok());
                Some(match minutes {
                    Some(minutes) => {
                        let seconds = (minutes * 60.0) as u64;
                        let name = String::new();
                        self.clock.does(Timing::Timer { name, seconds }, now)
                    }
                    None => self.clock.focus_or_pause(now),
                })
            }
            By::Bombers => {
                let press = match what.id.as_str() {
                    PLAY_PAUSE => self.sounds.play_or_pause(),
                    NEXT => self.sounds.press(Press::Next),
                    PREVIOUS => self.sounds.press(Press::Previous),
                    _ => return Some(self.choose(what)),
                };
                let is_nothing = press.is_none();
                self.pass_press(press);
                Some(is_nothing.then(|| "Nothing is playing that can do that".into()))
            }
        }
    }

    fn pass_press(&mut self, press: Option<Pressed>) {
        match press {
            Some((PLAYER, _, press)) => self.player.press(press),
            Some((who, id, press)) => self.tell(who, Tell::Press { id, press }),
            None => {}
        }
    }

    fn pass_presses(&mut self, presses: Vec<Pressed>) {
        for press in presses {
            self.pass_press(Some(press));
        }
    }

    /// Unplugged, it is whichever Windows uses until they are back.
    fn speakers_here(&self) -> &str {
        let chosen = self.settings.speakers();
        let here = self.speakers.iter().find(|one| one.id == chosen);
        here.map_or(settings::USUAL, |one| &one.id)
    }

    fn tell_music(&mut self) {
        let new = self.player.changed();
        for see in [See::Music, See::Songs, See::Stations] {
            if self.showing.asks(&see, new.contains(&see))
                && let Some(seen) = self.player.seen(&see)
            {
                let told = self.showing.heard(see, seen);
                self.tell_each(told);
            }
        }
    }

    fn mix(&self) -> Mixer {
        let chosen = self.settings.speakers();
        // Unplugged, they are still the ones chosen for when they are back.
        let speakers = self.speakers.iter().find(|one| one.id == chosen);
        let speakers = speakers.map(|one| one.name.clone());
        let mut mixer = self.sounds.mixer(&self.settings, speakers);
        let lock = self.lock.shown();
        for level in &mut mixer.sounds {
            if !lock.shows_sound(&level.sound) {
                hide(&mut level.sound);
            }
        }
        mixer
    }

    fn pass_on(&mut self, id: u64, n: u64, what: &Do) -> Option<Trouble> {
        let Some(look) = self.in_use else {
            return Some(Some("Bombers' window isn't open".into()));
        };
        self.next += 1;
        self.waiting.insert(self.next, (id, n));
        let (n, what) = (self.next, what.clone());
        self.tell(look, Tell::Do { n, what });
        None
    }

    fn choose(&mut self, what: &Do) -> Trouble {
        let setting = settings::find(&what.id);
        let (Some(setting), Some(with)) = (setting, what.with.as_deref()) else {
            return None;
        };
        if setting.id == settings::STARTUP
            && let Err(why) = self.start_with_windows(with == settings::ON)
        {
            return Some(format!("{why:#}"));
        }
        match (&setting.kind, what.for_app.as_deref()) {
            (_, Some(one)) => {
                let value = (with != SAME).then(|| setting.value(with));
                self.settings.choose_for(setting.id, one, value.as_ref());
            }
            (Kind::Theme, None) => {
                if let Some(theme) = self.themes.iter().find(|theme| theme.id == with) {
                    self.settings.wear(theme);
                }
            }
            _ => self.settings.choose(setting, &setting.value(with)),
        }
        self.changed = true;
        if settings::is_the_users(setting.id) && with != settings::ON {
            self.answers
                .stop(|_, _, asker, _| asker.switch() == setting.id);
            self.tell_stopped();
        }
        None
    }

    fn isnt_theirs(&self, id: u64, what: &str) -> bool {
        let asker = self.who.get(&id).and_then(|who| who.asker);
        // An address can say something to whoever has it, so no program sends one.
        let is_the_users = settings::is_the_users(what) || [DISCONNECT, WEB].contains(&what);
        is_the_users && asker != Some(Asker::Window)
    }

    /// With the number to answer, if it has to wait until Bombers is opened.
    fn is_behind_the_lock(&self, ask: &Ask) -> Option<u64> {
        let lock = self.lock.shown();
        match ask {
            Ask::WeatherAt { n, .. } => {
                return (!lock.shows(See::Weather.section())).then_some(*n);
            }
            Ask::Time { n, .. } => {
                return (!lock.shows(CLOCK)).then_some(*n);
            }
            Ask::OldSaves { n, .. } => {
                return (!lock.shows(GAMES)).then_some(*n);
            }
            // What it changes by its id is looked at where the notes are.
            Ask::Write { n, all } => {
                let sections = all.iter().filter_map(Write::section);
                let is_locked = sections.into_iter().any(|section| !lock.shows(section));
                return (is_locked || !lock.shows_anything()).then_some(*n);
            }
            Ask::TakeBack { n, .. } => {
                return (!lock.shows_anything()).then_some(*n);
            }
            Ask::Tune { n, .. } => {
                return (!lock.shows(See::Music.section())).then_some(*n);
            }
            _ if lock.shows_anything() => return None,
            _ => {}
        }
        match ask {
            Ask::Do { n, what } if !WHILE_LOCKED.contains(&what.id.as_str()) => Some(*n),
            Ask::Key { n, .. }
            | Ask::FirstKey { n, .. }
            | Ask::FirstKeys { n }
            | Ask::Bar { n, .. }
            | Ask::Connect { n, .. } => Some(*n),
            _ => None,
        }
    }

    fn ask_lock(
        &mut self,
        id: u64,
        n: u64,
        pin: Option<Secret>,
        to: Locking,
    ) -> Result<(), String> {
        if self.isnt_theirs(id, settings::LOCK_AFTER) {
            return Err(ONLY_THE_USER.into());
        }
        if let Locking::These(these) = &to {
            let list = self.list(id);
            let opens = list.iter().find(|thing| thing.id == OPEN);
            let opens = opens.map_or(&[][..], Thing::choices);
            // One that is gone for now stays locked for when it is back.
            let can_be = |id: &&String| {
                [EVERYTHING, GAMES].contains(&id.as_str())
                    || self.lock.has(id)
                    || opens.iter().any(|open| open.id == **id)
                    || self.apps.all.iter().any(|app| app.id == **id)
            };
            if let Some(unknown) = these.iter().find(|id| !can_be(id)) {
                return Err(format!("There is no {unknown} to lock"));
            }
        }
        self.lock.ask(id, n, pin, to)
    }

    fn look_at(&self, id: u64, n: u64, ai: NewAi) -> Result<(), String> {
        if self.isnt_theirs(id, settings::AI) {
            return Err(ONLY_THE_USER.into());
        }
        self.answers.look_at(id, n, ai)
    }

    fn connect(&mut self, found: Found) -> Result<(), String> {
        let Found { ai, key } = found;
        // What it is still saying came from the one before.
        self.answers.stop(|_, _, _, of| of == ai.id);
        self.tell_stopped();
        self.answers.keep(&ai, key)?;
        self.settings.connect(&ai);
        self.changed = true;
        self.tell_lists();
        Ok(())
    }

    fn disconnect(&mut self, ai: &str) -> Result<(), String> {
        self.answers.stop(|_, _, _, of| of == ai);
        self.tell_stopped();
        self.answers.forget(ai)?;
        self.settings.disconnect(ai);
        self.changed = true;
        self.tell_lists();
        Ok(())
    }

    fn ask_ai(&mut self, id: u64, n: u64, question: Question) -> Result<(), String> {
        let who = self.who.get(&id);
        let asker = who.and_then(|who| who.asker);
        let (Some(who), Some(asker)) = (who, asker) else {
            return Err("Only Bombers' own programs can use your AI".into());
        };
        if self.settings.ais().is_empty() {
            return Err("No AI is connected yet".into());
        }
        if !self.settings.is_on(asker.switch()) {
            return Err("It can't use your AI until you turn that on in the settings".into());
        }
        let ai = self.settings.ai();
        let (ai, model) = ai.ok_or("Choose first which AI answers, in the settings")?;
        let tell = who.tell.clone();
        self.answers.ask((id, n), asker, &ai, model, question, tell)
    }

    fn tell_stopped(&mut self) {
        let stopped = std::mem::take(&mut self.answers.stopped).into_iter();
        let told = stopped.map(|(id, n)| (id, n, Some("The answer was stopped".into())));
        self.done.extend(told);
    }

    fn start_with_windows(&self, is_on: bool) -> Result<()> {
        let startup = self.startup.as_ref();
        let startup = startup.context("Only your own Bombers can start with Windows")?;
        if is_on {
            startup.turn_on()
        } else {
            startup.turn_off()
        }
    }

    fn give_key(&mut self, id: u64, what: &Do, key: Option<&Key>, from: Option<&Do>) -> Trouble {
        if self.isnt_theirs(id, &what.id) {
            return Some(ONLY_THE_USER.into());
        }
        let list = self.list(id);
        let what = &what.clone().named(&list);
        match what.check(&list) {
            // The key then asks which one.
            Ok(_) | Err(Wrong::Unfinished(_)) => {}
            Err(why) => return Some(why.to_string()),
        }
        if let Some(why) = key.and_then(|key| self.is_taken(id, key, what, from)) {
            return Some(why);
        }
        self.settings.give_key(what, key);
        self.changed = true;
        None
    }

    // Also for something that has gone from the list since.
    fn first_key(&mut self, id: u64, what: &Do, from: Option<&Do>) -> Trouble {
        let what = &what.clone().named(&self.list(id));
        let first = keys::first_of(what);
        if let Some(why) = first.and_then(|key| self.is_taken(id, &key, what, from)) {
            return Some(why);
        }
        self.settings.first_key(what);
        self.changed = true;
        None
    }

    fn arrange_bar(&mut self, id: u64, bar: Option<Vec<Do>>) -> Trouble {
        let list = self.list(id);
        let before = self.settings.bar();
        let mut new: Vec<Do> = Vec::new();
        for line in bar.iter().flatten() {
            let line = line.clone().named(&list);
            // What is gone for now can stay where it was.
            if !before.contains(&line)
                && let Err(why) = line.check(&list)
            {
                return Some(why.to_string());
            }
            if !new.contains(&line) {
                new.push(line);
            }
        }
        self.settings.keep_bar(bar.map(|_| new).as_deref());
        self.changed = true;
        None
    }

    fn is_taken(&self, id: u64, key: &Key, by: &Do, from: Option<&Do>) -> Trouble {
        let chosen = self.chosen();
        let has = chosen.keys.get(key).filter(|has| *has != by)?;
        if from == Some(has) {
            return None;
        }
        let has = has.shown(&self.list(id));
        Some(format!("{} is already the key for {has}", key.shown()))
    }

    // One may have been put in the folder since.
    fn read_themes_again(&mut self) -> bool {
        let (themes, troubles) = themes::all(&self.folder);
        if themes == self.themes && troubles == self.theme_troubles {
            return false;
        }
        (self.themes, self.theme_troubles) = (themes, troubles);
        let themes = self.themes.clone();
        self.tell_all(|_| Tell::Themes(themes.clone()));
        self.tell_lists();
        // The one that is chosen may have gone, or come back.
        let chosen = self.chosen();
        self.tell_all(|_| Tell::Chosen(chosen.clone()));
        true
    }

    fn tell_lists(&self) {
        self.tell_all(|id| Tell::List(self.list(id)));
    }

    // What is asked elsewhere is about the look in use.
    fn list(&self, id: u64) -> Vec<Thing> {
        let look = |id: &u64| self.who.get(id)?.look.as_ref();
        let look = look(&id).or_else(|| look(self.in_use.as_ref()?));
        let here = Here {
            themes: &self.themes,
            speakers: &self.speakers,
            sounds: &heard(&self.mix()),
            ais: &self.settings.ais(),
            apps: &self.apps.all,
        };
        list(here, look)
    }

    fn chosen(&self) -> Chosen {
        Chosen {
            windows: self.region.chosen.clone(),
            ..self.settings.chosen(&self.themes, &self.theme_troubles)
        }
    }

    fn weigh(&self, chosen: &Chosen) {
        if let Some(unit) = chosen.is(settings::WEIGHT).and_then(Unit::read) {
            self.showing.notes().unit(unit);
        }
    }

    fn follow(&mut self, region: Region) {
        if region == self.region {
            return;
        }
        self.showing.notes().coin(region.coin.clone());
        self.region = region;
        let chosen = self.chosen();
        self.weigh(&chosen);
        self.tell_all(|_| Tell::Chosen(chosen.clone()));
    }

    // Whoever can't be told is about to leave.
    fn tell(&self, id: u64, tell: Tell) {
        if let Some(who) = self.who.get(&id) {
            let _ = who.tell.send(tell);
        }
    }

    fn tell_each(&self, told: Vec<(u64, Tell)>) {
        for (id, tell) in told {
            self.tell(id, tell);
        }
    }

    fn tell_all(&self, tell: impl Fn(u64) -> Tell) {
        for (id, _) in self.who.iter().filter(|(_, who)| who.is_greeted) {
            self.tell(*id, tell(*id));
        }
    }
}

/// What can have a level of its own.
fn heard(mixer: &Mixer) -> Vec<Choice> {
    let mut sounds: Vec<_> = mixer.sounds.iter().map(|level| &level.sound).collect();
    sounds.dedup_by(|a, b| a.id == b.id);
    let sounds = sounds.into_iter();
    sounds
        .map(|sound| Choice::new(&sound.id, &sound.name, ""))
        .collect()
}

fn hide(sound: &mut Sound) {
    sound.name = "Locked".into();
    sound.song = None;
}

#[cfg(test)]
mod tests {
    use shared::PAGE;

    use super::*;
    use shared::WINDOWS;
    use tokio::sync::mpsc::unbounded_channel;

    fn open(folder: &Path) -> Room {
        let (say, _) = unbounded_channel();
        Room::open(&Home::new(folder.into()).unwrap(), say).unwrap()
    }

    #[tokio::test]
    async fn the_first_thing_anyone_hears_is_everything() {
        let folder = tempfile::tempdir().unwrap();
        let mut room = open(folder.path());
        let (one, _heard) = unbounded_channel();
        let (two, mut hears) = unbounded_channel();
        room.hear(News::Came(1, one, None));
        room.hear(News::Came(2, two, None));
        let what = Do::new("corners").with("3");
        room.hear(News::Said(1, Ask::Do { n: 1, what }));
        room.settle();
        let hello = Ask::Hello {
            speaks: SPEAKS,
            look: None,
            opens: None,
        };
        room.hear(News::Said(2, hello));
        assert!(matches!(hears.try_recv(), Ok(Tell::State(_))));
    }

    #[tokio::test]
    async fn an_added_app_opens_in_the_window_that_has_a_place_for_it() {
        let folder = tempfile::tempdir().unwrap();
        let mut room = open(folder.path());
        room.apps.all = vec![Choice::new("a-board", "Board", "")];
        let (one, _heard) = unbounded_channel();
        let (window, mut hears) = unbounded_channel();
        room.hear(News::Came(1, one, None));
        room.hear(News::Came(2, window, None));
        let mut look = Look::default();
        look.can.insert(START.into(), Vec::new());
        let hello = Ask::Hello {
            speaks: SPEAKS,
            look: Some(look),
            opens: None,
        };
        room.hear(News::Said(2, hello));
        let what = Do::new(START).with("a-board");
        let asked = what.clone();
        room.hear(News::Said(1, Ask::Do { n: 1, what: asked }));
        let told = std::iter::from_fn(|| hears.try_recv().ok());
        let told: Vec<_> = told
            .filter_map(|tell| match tell {
                Tell::Do { what, .. } => Some(what),
                _ => None,
            })
            .collect();
        assert_eq!(told, [what]);
    }

    #[tokio::test]
    async fn a_program_opens_a_page_in_the_window_but_no_address() {
        let folder = tempfile::tempdir().unwrap();
        let mut room = open(folder.path());
        let (one, mut answers) = unbounded_channel();
        let (window, mut hears) = unbounded_channel();
        room.hear(News::Came(1, one, None));
        room.hear(News::Came(2, window, None));
        let mut look = Look::default();
        for id in [PAGE, WEB] {
            look.can.insert(id.into(), Vec::new());
        }
        let hello = Ask::Hello {
            speaks: SPEAKS,
            look: Some(look),
            opens: None,
        };
        room.hear(News::Said(2, hello));
        let page = Do::new(PAGE).with("1a2b");
        for (n, what) in [(1, page.clone()), (2, Do::new(WEB).with("example.com"))] {
            room.hear(News::Said(1, Ask::Do { n, what }));
        }
        room.settle();
        let told = std::iter::from_fn(|| hears.try_recv().ok());
        let told: Vec<_> = told
            .filter_map(|tell| match tell {
                Tell::Do { what, .. } => Some(what),
                _ => None,
            })
            .collect();
        assert_eq!(told, [page]);
        let mut answers = std::iter::from_fn(|| answers.try_recv().ok());
        let no = Some(ONLY_THE_USER.to_owned());
        assert!(answers.any(|tell| tell
            == Tell::Done {
                n: 2,
                trouble: no.clone()
            }));
    }

    #[tokio::test]
    async fn what_isnt_picked_follows_windows_and_what_is_stays() {
        let folder = tempfile::tempdir().unwrap();
        let mut room = open(folder.path());
        let is = |room: &Room, id: &str| room.chosen().is(id).map(ToOwned::to_owned);
        assert_eq!(is(&room, settings::WEEK).as_deref(), Some(settings::MONDAY));
        let what = Do::new(settings::DATES).with(settings::YEAR_FIRST);
        room.choose(&what);
        let mut region = room.region.clone();
        for (id, to) in [
            (settings::WEEK, settings::SUNDAY),
            (settings::DATES, settings::MONTH_FIRST),
        ] {
            region.chosen.insert(id.into(), to.into());
        }
        room.hear(News::Windows(region));
        assert_eq!(is(&room, settings::WEEK).as_deref(), Some(settings::SUNDAY));
        let dates = is(&room, settings::DATES);
        assert_eq!(dates.as_deref(), Some(settings::YEAR_FIRST));
        room.choose(&Do::new(settings::DATES).with(WINDOWS));
        let dates = is(&room, settings::DATES);
        assert_eq!(dates.as_deref(), Some(settings::MONTH_FIRST));
    }

    #[tokio::test]
    async fn with_nobody_there_it_stays_only_in_the_background() {
        let folder = tempfile::tempdir().unwrap();
        let mut room = open(folder.path());
        assert!(room.has_icon() && room.is_needed());

        let (tell, _told) = unbounded_channel();
        room.hear(News::Came(1, tell, None));
        let what = Do::new("background").with("off");
        room.hear(News::Said(1, Ask::Do { n: 1, what }));
        assert!(!room.has_icon() && room.is_needed());
        room.hear(News::Left(1));
        assert!(!room.is_needed());
    }

    #[tokio::test]
    async fn the_music_is_told_to_who_looks_and_only_when_it_changes() {
        let folder = tempfile::tempdir().unwrap();
        let mut room = open(folder.path());
        let (tell, mut hears) = unbounded_channel();
        room.hear(News::Came(1, tell, None));
        room.hear(News::Said(1, Ask::Sees(vec![See::Music])));
        room.settle();
        let mut speed = || {
            let Ok(Tell::Seen { seen, .. }) = hears.try_recv() else {
                return None;
            };
            let Seen::Music(music) = *seen else {
                panic!("it said something else");
            };
            Some(music.speed)
        };
        assert_eq!(speed(), Some(1.0));
        room.settle();
        assert_eq!(speed(), None);
        let to = shared::see::Tune::Speed(1.5);
        room.hear(News::Said(1, Ask::Tune { n: 1, to }));
        room.settle();
        assert_eq!(speed(), Some(1.5));
    }
}
