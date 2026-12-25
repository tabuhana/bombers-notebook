//! The music player. Bombers plays it itself, so it goes on with the window closed.

mod aac;
mod equal;
mod files;
mod hls;
mod net;
mod out;
mod pipe;
mod resample;
mod song;
mod source;
mod spectrum;
mod stations;
mod stretch;
mod titles;
mod ts;

use std::collections::BTreeSet;
use std::hash::{BuildHasher, RandomState};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use shared::see::{Music, Repeat, See, Seen, Songs, Stations, Track, Tune};
use shared::{Home, Press, Song, Sound, SoundKind};
use tokio::runtime::Handle;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;
use tokio::time::sleep;

use crate::room::News;
use crate::settings::USUAL;
pub use out::Out;
pub use pipe::Pipe;
use song::{Heard, Order, Playing, Start};
pub use spectrum::{BARS, Spectrum};

/// What everything is played at.
pub const RATE: u32 = 48_000;
/// What it is called in the mixer, and what it is locked with.
pub const MUSIC: &str = "music";
/// Previous begins the song again once it is this far, in seconds.
const BEGINS_AGAIN: f64 = 3.0;
const SPEEDS: std::ops::RangeInclusive<f32> = 0.5..=2.0;
const LOUDER: std::ops::RangeInclusive<f32> = -12.0..=12.0;
/// Changes that come close together are saved once.
const SAVED_AFTER: Duration = Duration::from_secs(1);
/// What the speakers still have when a song has been read.
const REST: Duration = Duration::from_millis(600);
const READ_AT_ONCE: usize = 50;

const NOTHING: &str = "There is no music on the list yet";
const NOT_HERE: &str = "That isn't on the list";

type Trouble = Option<String>;
/// Who asked, and with which number.
type Asked = (u64, u64);

/// What comes back to the player.
pub enum Word {
    Heard(Heard),
    /// Why there is no sound. None once there is.
    Speakers(Trouble),
    Found(Asked, Result<Vec<Track>, String>),
    Added(Asked, Vec<Track>),
    /// What songs say of themselves.
    Read(Vec<Track>),
    Save,
}

pub struct Player {
    file: PathBuf,
    covers: PathBuf,
    say: UnboundedSender<News>,
    kept: Kept,
    /// Each place on the list once, in the order they are played.
    order: Vec<usize>,
    now: Now,
    deck: Deck,
    stations: Vec<Track>,
    looking: Option<Asked>,
    changed: BTreeSet<See>,
    is_unsaved: bool,
}

/// What there still is the next time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    list: Vec<Track>,
    index: Option<usize>,
    seconds: f64,
    shuffle: bool,
    repeat: Repeat,
    speed: f32,
    bands: Vec<f32>,
    kept: Vec<Track>,
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            index: None,
            seconds: 0.0,
            shuffle: false,
            repeat: Repeat::Off,
            speed: 1.0,
            bands: vec![0.0; equal::BANDS],
            kept: Vec::new(),
        }
    }
}

#[derive(Default)]
struct Now {
    /// The number of the song that is heard. None when it has to be begun first.
    song: Option<u64>,
    /// The one that comes right after it, and its place on the list.
    coming: Option<(u64, usize)>,
    /// All of it has been read.
    read: Option<u64>,
    is_playing: bool,
    is_loading: bool,
    is_live: bool,
    /// What a station says it plays.
    title: Option<String>,
    trouble: Trouble,
    has_no_speakers: Trouble,
    /// When it was as far as `Kept::seconds`.
    at: Option<Timestamp>,
    /// How many in a row couldn't be played.
    broken: usize,
}

struct Deck {
    pipe: Arc<Pipe>,
    out: Out,
    say: UnboundedSender<News>,
    runtime: Handle,
    count: u64,
    speakers: String,
    /// The song that is being read. It ends when these are dropped.
    playing: Option<(mpsc::Sender<Order>, watch::Sender<()>)>,
}

impl Deck {
    fn start(&mut self, from: String, seconds: f64, speed: f32, is_after: bool) -> u64 {
        self.count += 1;
        let song = self.count;
        self.pipe.begin(song, is_after);
        let (tell, orders) = mpsc::channel();
        let (keep, stop) = watch::channel(());
        self.playing = Some((tell, keep));
        let say = self.say.clone();
        let playing = Playing {
            start: Start {
                song,
                from,
                seconds,
                speed,
            },
            pipe: self.pipe.clone(),
            orders,
            net: net::Net {
                runtime: self.runtime.clone(),
                stop,
            },
            say: move |heard| drop(say.send(News::Music(Word::Heard(heard)))),
        };
        thread::spawn(move || playing.play());
        song
    }

    fn stop(&mut self) {
        self.count += 1;
        self.pipe.begin(self.count, false);
        self.playing = None;
    }

    fn order(&self, order: Order) {
        if let Some((tell, _)) = &self.playing {
            let _ = tell.send(order);
        }
    }

    fn turn(&self, is_on: bool) {
        self.pipe.turn(is_on);
        self.out.turn(is_on);
        if is_on {
            self.order(Order::Wake);
        }
    }
}

impl Player {
    /// Only the user's own Bombers can be heard.
    pub fn new(home: &Home, say: UnboundedSender<News>) -> Self {
        let file = home.folder.join("music.json");
        let covers = home.folder.join("covers");
        let kept = std::fs::read_to_string(&file).ok();
        let kept: Option<Kept> = kept.and_then(|kept| serde_json::from_str(&kept).ok());
        let mut kept = kept.unwrap_or_default();
        kept.index = kept.index.filter(|index| *index < kept.list.len());
        if kept.bands.len() != equal::BANDS {
            kept.bands = vec![0.0; equal::BANDS];
        }
        let pipe = Arc::new(Pipe::default());
        pipe.bands(&kept.bands);
        let tell = say.clone();
        let out = Out::new(pipe.clone(), !home.is_the_usual(), move |trouble| {
            let _ = tell.send(News::Music(Word::Speakers(trouble)));
        });
        let used: Vec<Track> = kept.list.iter().chain(&kept.kept).cloned().collect();
        let old = covers.clone();
        thread::spawn(move || files::forget_covers(&old, used.iter()));
        let mut player = Self {
            file,
            covers,
            say: say.clone(),
            kept,
            order: Vec::new(),
            now: Now::default(),
            deck: Deck {
                pipe,
                out,
                say,
                runtime: Handle::current(),
                count: 0,
                speakers: USUAL.into(),
                playing: None,
            },
            stations: Vec::new(),
            looking: None,
            changed: BTreeSet::new(),
            is_unsaved: false,
        };
        player.put_in_order();
        player
    }

    pub fn pipe(&self) -> Arc<Pipe> {
        self.deck.pipe.clone()
    }

    /// From 0 to 1.
    pub fn level(&self, level: f64) {
        self.deck.pipe.level(level as f32);
    }

    pub fn speakers(&mut self, id: &str) {
        if self.deck.speakers != id {
            self.deck.speakers = id.into();
            self.deck.out.speakers(id.into());
        }
    }

    /// What it is in the mixer, while there is something to play.
    pub fn sound(&self) -> Option<Sound> {
        let song = self.track()?.song;
        let mut can = vec![Press::Play, Press::Pause, Press::Previous];
        if self.next(true).is_some() {
            can.push(Press::Next);
        }
        Some(Sound {
            id: MUSIC.into(),
            name: "Music".into(),
            kind: SoundKind::Music,
            section: Some(MUSIC.into()),
            is_playing: self.now.is_playing,
            has_music: false,
            song: Some(song),
            can,
        })
    }

    pub fn press(&mut self, press: Press) {
        match press {
            Press::Play => drop(self.go_on()),
            Press::Pause => self.pause(),
            Press::Next => {
                if let Some(index) = self.next(true) {
                    self.play(index, 0.0);
                }
            }
            Press::Previous => self.previous(),
        }
    }

    /// What has changed since the last time.
    pub fn changed(&mut self) -> BTreeSet<See> {
        std::mem::take(&mut self.changed)
    }

    pub fn seen(&self, see: &See) -> Option<Seen> {
        Some(match see {
            See::Music => Seen::Music(Music {
                now: self.track(),
                index: self.kept.index,
                is_playing: self.now.is_playing,
                is_loading: self.now.is_loading,
                is_live: self.now.is_live,
                trouble: self
                    .now
                    .trouble
                    .clone()
                    .or_else(|| self.now.has_no_speakers.clone()),
                position: self.position(),
                at: Some(Timestamp::now()),
                next: self.next(false).map(|index| self.kept.list[index].clone()),
                shuffle: self.kept.shuffle,
                repeat: self.kept.repeat,
                speed: self.kept.speed,
                bands: self.kept.bands.clone(),
            }),
            See::Songs => Seen::Songs(Songs {
                list: self.kept.list.clone(),
            }),
            See::Stations => Seen::Stations(Stations {
                found: self.stations.clone(),
                kept: self.kept.kept.clone(),
            }),
            _ => return None,
        })
    }

    /// None when it is done later.
    pub fn tune(&mut self, asked: Asked, to: Tune) -> Option<Trouble> {
        let trouble = match to {
            Tune::Play { list, from } => {
                if from >= list.len() {
                    return Some(Some(NOTHING.into()));
                }
                self.read(&list);
                (self.kept.list, self.kept.index) = (list, Some(from));
                self.put_in_order();
                self.play(from, 0.0);
                self.change([See::Songs]);
                None
            }
            Tune::Add(from) => {
                let say = self.say.clone();
                thread::spawn(move || {
                    let _ = say.send(News::Music(Word::Added(asked, files::all(&from))));
                });
                return None;
            }
            Tune::Drop { index } => self.take_off(index),
            Tune::Jump { index } if index < self.kept.list.len() => {
                self.play(index, 0.0);
                None
            }
            Tune::Jump { .. } => Some(NOT_HERE.into()),
            Tune::Seek { seconds } => self.seek(seconds),
            Tune::Shuffle(is_on) => {
                self.kept.shuffle = is_on;
                self.put_in_order();
                None
            }
            Tune::Repeat(repeat) => {
                self.kept.repeat = repeat;
                None
            }
            Tune::Speed(speed) if SPEEDS.contains(&speed) => {
                self.stand_at(self.position());
                self.kept.speed = speed;
                self.deck.order(Order::Speed(speed));
                None
            }
            Tune::Speed(_) => Some("The speed goes from half to twice".into()),
            Tune::Bands(bands) if is_right(&bands) => {
                self.deck.pipe.bands(&bands);
                self.kept.bands = bands;
                None
            }
            Tune::Bands(_) => Some("There are ten bands, each from -12 to 12".into()),
            Tune::Find { words } => {
                self.looking = Some(asked);
                let say = self.say.clone();
                self.deck.runtime.spawn(async move {
                    let found = stations::find(&words).await;
                    let _ = say.send(News::Music(Word::Found(asked, found)));
                });
                return None;
            }
            Tune::Keep(track) => {
                if !self.kept.kept.iter().any(|kept| kept.from == track.from) {
                    self.kept.kept.push(track);
                }
                self.change([See::Stations]);
                None
            }
            Tune::Forget { from } => {
                self.kept.kept.retain(|kept| kept.from != from);
                self.change([See::Stations]);
                None
            }
        };
        self.change([See::Music]);
        self.save_soon();
        Some(trouble)
    }

    /// Gives what is done now, for whoever asked.
    pub fn hear(&mut self, word: Word) -> Option<(Asked, Trouble)> {
        match word {
            Word::Heard(heard) => self.hear_song(heard),
            Word::Speakers(trouble) => self.now.has_no_speakers = trouble,
            Word::Found(asked, found) => {
                let is_last = self.looking == Some(asked);
                let trouble = match found {
                    Ok(found) if is_last => {
                        self.stations = found;
                        self.change([See::Stations]);
                        None
                    }
                    Ok(_) => None,
                    Err(why) => Some(why),
                };
                return Some((asked, trouble));
            }
            Word::Added(asked, new) => {
                if new.is_empty() {
                    return Some((asked, Some("There is no music in it".into())));
                }
                self.read(&new);
                self.kept.list.extend(new);
                self.kept.index = self.kept.index.or(Some(0));
                self.put_in_order();
                self.save_soon();
                self.change([See::Songs, See::Music]);
                return Some((asked, None));
            }
            Word::Read(read) => {
                let all = self.kept.list.iter_mut().chain(&mut self.kept.kept);
                for track in all {
                    if let Some(new) = read.iter().find(|new| new.from == track.from) {
                        *track = new.clone();
                    }
                }
                self.save_soon();
                self.change([See::Songs, See::Stations]);
            }
            Word::Save => {
                self.save();
                return None;
            }
        }
        self.change([See::Music]);
        None
    }

    fn hear_song(&mut self, heard: Heard) {
        match heard {
            Heard::Plays {
                song,
                seconds,
                length,
                is_live,
            } => {
                if let Some((_, index)) = self.now.coming.filter(|(coming, _)| *coming == song) {
                    self.now.coming = None;
                    self.now.song = Some(song);
                    self.now.title = None;
                    self.kept.index = Some(index);
                    self.save_soon();
                }
                if self.now.song != Some(song) {
                    return;
                }
                (self.now.is_live, self.now.is_loading) = (is_live, false);
                (self.now.trouble, self.now.broken) = (None, 0);
                self.stand_at(seconds);
                let track = self.kept.index.map(|index| &mut self.kept.list[index]);
                if let Some(track) = track.filter(|track| track.length != length) {
                    track.length = length;
                    self.change([See::Songs]);
                }
                self.follow_on();
            }
            Heard::Read(song) => {
                self.now.read = Some(song);
                self.follow_on();
            }
            Heard::Ended(song) if self.now.song == Some(song) && self.now.coming.is_none() => {
                if self.now.is_live {
                    self.now.trouble = Some("The station has stopped".into());
                } else {
                    self.kept.index = self.order.first().copied();
                }
                self.stand_at(0.0);
                self.end();
            }
            Heard::Title(song, title) if self.now.song == Some(song) => {
                self.now.title = Some(title).filter(|title| !title.is_empty());
            }
            Heard::Lost(song) if self.now.song == Some(song) => {
                self.now.trouble = Some("The station is gone. Trying again".into());
                self.now.is_loading = true;
            }
            Heard::Back(song) if self.now.song == Some(song) => {
                (self.now.trouble, self.now.is_loading) = (None, false);
            }
            Heard::Broke(song, why) => self.pass_over(song, why),
            Heard::Ended(_) | Heard::Title(..) | Heard::Lost(_) | Heard::Back(_) => {}
        }
    }

    /// The next song right after this one, once this one has been read.
    fn follow_on(&mut self) {
        let is_read = self.now.song.is_some() && self.now.read == self.now.song;
        if !is_read || self.now.coming.is_some() || self.now.is_live {
            return;
        }
        if let Some(index) = self.next(false) {
            self.comes(index);
        }
    }

    fn comes(&mut self, index: usize) {
        if self.kept.shuffle && self.order.first() == Some(&index) {
            // All of it has been played, so it is mixed anew.
            self.mix(Some(index));
        }
        let from = self.kept.list[index].from.clone();
        let song = self.deck.start(from, 0.0, self.kept.speed, true);
        self.now.coming = Some((song, index));
    }

    /// One that can't be played. What the user picked says why, and what came by itself makes
    /// way for the next.
    fn pass_over(&mut self, song: u64, why: String) {
        if let Some((_, index)) = self.now.coming.filter(|(coming, _)| *coming == song) {
            self.now.coming = None;
            self.now.broken += 1;
            let title = &self.kept.list[index].song.title;
            self.now.trouble = Some(format!("{title}: {why}"));
            let next = self.after(index);
            if let Some(next) = next.filter(|_| self.now.broken < self.kept.list.len()) {
                return self.comes(next);
            }
            self.ends_soon();
        } else if self.now.song == Some(song) {
            self.now.trouble = Some(why);
            self.end();
        }
    }

    /// Nothing comes any more, and the last bit is still heard.
    fn ends_soon(&self) {
        let Some(song) = self.now.song else { return };
        let say = self.say.clone();
        self.deck.runtime.spawn(async move {
            sleep(REST).await;
            let _ = say.send(News::Music(Word::Heard(Heard::Ended(song))));
        });
    }

    /// The song that is on, as a station says it if it is one.
    fn track(&self) -> Option<Track> {
        let mut track = self.kept.list.get(self.kept.index?)?.clone();
        if let Some(title) = &self.now.title {
            let station = std::mem::replace(&mut track.song, song(title));
            track.album = Some(station.title);
        }
        Some(track)
    }

    fn play(&mut self, index: usize, seconds: f64) {
        let track = &self.kept.list[index];
        let song = self
            .deck
            .start(track.from.clone(), seconds, self.kept.speed, false);
        self.kept.index = Some(index);
        self.now = Now {
            song: Some(song),
            is_playing: true,
            is_loading: true,
            has_no_speakers: self.now.has_no_speakers.take(),
            ..Now::default()
        };
        self.stand_at(seconds);
        self.deck.turn(true);
        self.save_soon();
        self.change([See::Music]);
    }

    fn go_on(&mut self) -> Trouble {
        let Some(index) = self.kept.index.or(self.order.first().copied()) else {
            return Some(NOTHING.into());
        };
        if self.now.is_playing {
            return None;
        }
        if self.now.song.is_some() {
            self.now.is_playing = true;
            self.stand_at(self.kept.seconds);
            self.deck.turn(true);
            self.change([See::Music]);
        } else {
            self.play(index, self.kept.seconds);
        }
        None
    }

    pub fn pause(&mut self) {
        if !self.now.is_playing {
            return;
        }
        self.stand_at(self.position());
        self.now.is_playing = false;
        self.deck.turn(false);
        if self.now.is_live || self.now.is_loading {
            // It would go on from here an hour later, and a station is about now.
            self.end();
        }
        self.save_soon();
        self.change([See::Music]);
    }

    /// Nothing is read any more. To play goes from `Kept::seconds`.
    fn end(&mut self) {
        if self.now.is_live {
            self.kept.seconds = 0.0;
        }
        self.deck.stop();
        self.deck.turn(false);
        self.now = Now {
            trouble: self.now.trouble.take(),
            has_no_speakers: self.now.has_no_speakers.take(),
            ..Now::default()
        };
        self.save_soon();
        self.change([See::Music]);
    }

    fn previous(&mut self) {
        let Some(index) = self.kept.index else {
            return;
        };
        let place = self.order.iter().position(|one| *one == index).unwrap_or(0);
        let before = match place.checked_sub(1) {
            Some(before) => Some(self.order[before]),
            None if self.kept.repeat == Repeat::Off => None,
            None => self.order.last().copied(),
        };
        let is_far = self.position() > BEGINS_AGAIN && !self.now.is_live;
        self.play(before.filter(|_| !is_far).unwrap_or(index), 0.0);
    }

    fn seek(&mut self, seconds: f64) -> Trouble {
        let index = self.kept.index?;
        if self.now.is_live {
            return Some("A station plays what is on now".into());
        }
        if !seconds.is_finite() {
            return Some("There is no such place in it".into());
        }
        let end = self.kept.list[index].length.unwrap_or(f64::MAX);
        let seconds = seconds.clamp(0.0, end);
        if self.now.coming.is_some() {
            // Its end has been read, and the next one has begun already.
            self.play(index, seconds);
        } else {
            self.deck.order(Order::Seek(seconds));
            self.now.read = None;
            self.stand_at(seconds);
        }
        None
    }

    fn take_off(&mut self, index: usize) -> Trouble {
        if index >= self.kept.list.len() {
            return Some(NOT_HERE.into());
        }
        let is_on = self.kept.index == Some(index);
        let was_playing = self.now.is_playing;
        self.kept.list.remove(index);
        let moved = |place: usize| if place > index { place - 1 } else { place };
        if is_on {
            self.end();
            self.now.trouble = None;
            self.kept.seconds = 0.0;
            let last = self.kept.list.len().checked_sub(1);
            self.kept.index = last.map(|last| index.min(last));
        } else {
            self.kept.index = self.kept.index.map(moved);
        }
        let coming = self.now.coming.take();
        self.put_in_order();
        match (coming, self.kept.index) {
            (Some((_, place)), _) if place == index => match self.next(false) {
                Some(next) => self.comes(next),
                None => self.ends_soon(),
            },
            (Some((song, place)), _) => self.now.coming = Some((song, moved(place))),
            (None, Some(now)) if is_on && was_playing => self.play(now, 0.0),
            _ => {}
        }
        self.change([See::Songs]);
        None
    }

    /// What comes after the one that is on. By itself, or because the user wants the next.
    fn next(&self, is_by_hand: bool) -> Option<usize> {
        let index = self.kept.index?;
        if self.kept.repeat == Repeat::One && !is_by_hand {
            return Some(index);
        }
        self.after(index)
    }

    fn after(&self, index: usize) -> Option<usize> {
        let place = self.order.iter().position(|one| *one == index)?;
        let next = self.order.get(place + 1);
        next.or_else(|| {
            let goes_on = self.kept.repeat != Repeat::Off;
            self.order.first().filter(|_| goes_on)
        })
        .copied()
    }

    fn put_in_order(&mut self) {
        self.order = (0..self.kept.list.len()).collect();
        if self.kept.shuffle {
            self.mix(self.kept.index);
        }
    }

    /// With this one first, so that every other one still comes.
    fn mix(&mut self, first: Option<usize>) {
        let any = RandomState::new();
        for last in (1..self.order.len()).rev() {
            let with = any.hash_one(last) % (last as u64 + 1);
            self.order.swap(last, with as usize);
        }
        let place = first.and_then(|first| self.order.iter().position(|one| *one == first));
        if let Some(place) = place {
            self.order.swap(0, place);
        }
    }

    fn position(&self) -> f64 {
        let Some(at) = self
            .now
            .at
            .filter(|_| self.now.is_playing && !self.now.is_loading)
        else {
            return self.kept.seconds;
        };
        let since = Timestamp::now().duration_since(at).as_secs_f64().max(0.0);
        let speed = if self.now.is_live {
            1.0
        } else {
            f64::from(self.kept.speed)
        };
        let end = self.kept.index.and_then(|on| self.kept.list[on].length);
        (self.kept.seconds + since * speed).min(end.unwrap_or(f64::MAX))
    }

    fn stand_at(&mut self, seconds: f64) {
        self.kept.seconds = seconds;
        self.now.at = Some(Timestamp::now());
    }

    fn change<const N: usize>(&mut self, sees: [See; N]) {
        self.changed.extend(sees);
    }

    /// What the files say of themselves, a few at a time.
    fn read(&self, tracks: &[Track]) {
        let new = tracks
            .iter()
            .filter(|track| track.length.is_none() && !net::is_address(&track.from));
        let new: Vec<Track> = new.cloned().collect();
        let (say, covers) = (self.say.clone(), self.covers.clone());
        if new.is_empty() {
            return;
        }
        thread::spawn(move || {
            for some in new.chunks(READ_AT_ONCE) {
                let read = some.iter().filter_map(|track| files::read(track, &covers));
                let read = Word::Read(read.collect());
                if say.send(News::Music(read)).is_err() {
                    return;
                }
            }
        });
    }

    fn save_soon(&mut self) {
        if std::mem::replace(&mut self.is_unsaved, true) {
            return;
        }
        let say = self.say.clone();
        self.deck.runtime.spawn(async move {
            sleep(SAVED_AFTER).await;
            let _ = say.send(News::Music(Word::Save));
        });
    }

    // Not saved, it only begins somewhere else the next time.
    fn save(&mut self) {
        self.is_unsaved = false;
        let mut kept = self.kept.clone();
        kept.seconds = self.position();
        if let Ok(kept) = serde_json::to_string(&kept) {
            let new = self.file.with_extension("new");
            let _ = std::fs::write(&new, kept).and_then(|()| std::fs::rename(&new, &self.file));
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if self.is_unsaved || self.now.is_playing {
            self.save();
        }
    }
}

fn is_right(bands: &[f32]) -> bool {
    bands.len() == equal::BANDS && bands.iter().all(|band| LOUDER.contains(band))
}

/// Stations say it as one: who it is by, and then what it is called.
fn song(title: &str) -> Song {
    let (by, title) = title.split_once(" - ").unwrap_or(("", title));
    Song {
        title: title.trim().into(),
        by: by.trim().into(),
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;
    use std::path::Path;

    use super::*;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
    use tokio::time::timeout;

    /// Half as loud as it can be, on both sides.
    pub fn tone(high: f64, rate: u32, seconds: f64) -> Vec<f32> {
        let all = 0..(f64::from(rate) * seconds) as u32;
        all.flat_map(|n| {
            let turn = f64::from(n) * high * TAU / f64::from(rate);
            [turn.sin() as f32 * 0.5; 2]
        })
        .collect()
    }

    /// How high the middle of it is, at the one rate.
    pub fn pitch(samples: &[f32]) -> f64 {
        let middle = &samples[samples.len() / 8 * 2..samples.len() / 8 * 6];
        let left: Vec<f32> = middle.iter().step_by(2).copied().collect();
        let ups = left.windows(2).enumerate();
        let ups: Vec<f64> = ups
            .filter(|(_, two)| two[0] < 0.0 && two[1] >= 0.0)
            .map(|(n, two)| n as f64 + f64::from(two[0] / (two[0] - two[1])))
            .collect();
        let (first, last) = (ups[0], ups[ups.len() - 1]);
        (ups.len() - 1) as f64 * f64::from(RATE) / (last - first)
    }

    /// A file with both sides.
    pub fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
        let long = samples.len() as u32 * 2;
        let mut all = b"RIFF".to_vec();
        all.extend((36 + long).to_le_bytes());
        all.extend(b"WAVEfmt ");
        all.extend(16_u32.to_le_bytes());
        all.extend([1, 0, 2, 0]);
        all.extend(rate.to_le_bytes());
        all.extend((rate * 4).to_le_bytes());
        all.extend([4, 0, 16, 0]);
        all.extend(b"data");
        all.extend(long.to_le_bytes());
        all.extend(samples.iter().flat_map(|one| one.to_le_bytes()));
        all
    }

    struct Pc {
        folder: tempfile::TempDir,
        player: Player,
        hears: UnboundedReceiver<News>,
    }

    impl Pc {
        fn new() -> Self {
            Self::with(tempfile::tempdir().unwrap())
        }

        fn with(folder: tempfile::TempDir) -> Self {
            let (say, hears) = unbounded_channel();
            let home = Home::new(folder.path().into()).unwrap();
            let player = Player::new(&home, say);
            Self {
                folder,
                player,
                hears,
            }
        }

        /// A song of so many seconds.
        fn song(&self, name: &str, seconds: f64) -> String {
            let samples = tone(440.0, RATE, seconds).into_iter();
            let samples: Vec<i16> = samples.map(|one| (one * 9_000.0) as i16).collect();
            let file = self.folder.path().join(name);
            std::fs::write(&file, wav(&samples, RATE)).unwrap();
            file.to_string_lossy().into_owned()
        }

        async fn until(&mut self, what: &str, is: impl Fn(&Player) -> bool) {
            let wait = async {
                while !is(&self.player) {
                    if let Some(News::Music(word)) = self.hears.recv().await {
                        self.player.hear(word);
                    }
                }
            };
            let long = Duration::from_secs(10);
            timeout(long, wait)
                .await
                .unwrap_or_else(|_| panic!("{what}"));
        }

        fn tune(&mut self, to: Tune) {
            assert_eq!(self.player.tune((1, 1), to), Some(None));
        }

        async fn add(&mut self, songs: &[String]) {
            let long = self.player.kept.list.len() + songs.len();
            assert!(
                self.player
                    .tune((1, 1), Tune::Add(songs.to_vec()))
                    .is_none()
            );
            self.until("they are there", |player| player.kept.list.len() == long)
                .await;
        }

        fn music(&self) -> Music {
            let Some(Seen::Music(music)) = self.player.seen(&See::Music) else {
                panic!("no music");
            };
            music
        }
    }

    fn is_heard(player: &Player) -> bool {
        player.now.is_playing && !player.now.is_loading
    }

    #[tokio::test]
    async fn songs_play_one_after_the_other_and_then_it_ends() {
        let mut pc = Pc::new();
        assert!(pc.player.sound().is_none());
        let songs = [pc.song("1.wav", 0.8), pc.song("2.wav", 0.8)];
        pc.add(&songs).await;
        assert!(!pc.player.sound().unwrap().is_playing);
        pc.tune(Tune::Jump { index: 0 });
        assert!(pc.music().is_loading);
        pc.until("the first is heard", is_heard).await;
        assert_eq!(pc.music().index, Some(0));
        assert!((pc.music().now.unwrap().length.unwrap() - 0.8).abs() < 0.01);
        pc.until("the second is heard", |player| {
            is_heard(player) && player.kept.index == Some(1)
        })
        .await;
        pc.until("it ends", |player| !player.now.is_playing).await;
        // To play goes from the beginning again.
        assert_eq!((pc.music().index, pc.music().position), (Some(0), 0.0));
        assert_eq!(pc.music().trouble, None);
    }

    #[tokio::test]
    async fn it_stands_still_while_it_is_paused_and_can_be_moved_in() {
        let mut pc = Pc::new();
        let song = pc.song("1.wav", 20.0);
        pc.add(&[song]).await;
        pc.player.press(Press::Play);
        pc.until("it is heard", is_heard).await;
        pc.tune(Tune::Seek { seconds: 12.0 });
        pc.until("it is there", |player| player.position() >= 12.0)
            .await;
        pc.player.press(Press::Pause);
        let at = pc.music().position;
        assert!((12.0..14.0).contains(&at), "{at}");
        sleep(Duration::from_millis(100)).await;
        assert_eq!(pc.music().position, at);
        pc.player.press(Press::Play);
        sleep(Duration::from_millis(100)).await;
        assert!(pc.music().position > at);
        // Far in, it begins again instead of the one before.
        pc.player.press(Press::Previous);
        assert_eq!(pc.music().position, 0.0);
    }

    #[tokio::test]
    async fn what_cant_be_played_makes_way_and_what_was_picked_says_why() {
        let mut pc = Pc::new();
        let (good, bad) = (pc.song("1.wav", 0.6), pc.song("2.wav", 0.1));
        let last = pc.song("3.wav", 0.6);
        pc.add(&[good, bad.clone(), last]).await;
        std::fs::remove_file(bad).unwrap();
        pc.tune(Tune::Jump { index: 0 });
        pc.until("the last is heard", |player| {
            is_heard(player) && player.kept.index == Some(2)
        })
        .await;
        pc.tune(Tune::Jump { index: 1 });
        pc.until("it stops", |player| !player.now.is_playing).await;
        assert!(pc.music().trouble.is_some());
        assert_eq!(pc.music().index, Some(1));
    }

    #[tokio::test]
    async fn mixed_every_song_still_comes_once() {
        let mut pc = Pc::new();
        let songs: Vec<String> = (0..30)
            .map(|n| pc.song(&format!("{n}.wav"), 0.01))
            .collect();
        pc.add(&songs).await;
        pc.player.kept.index = Some(4);
        pc.tune(Tune::Shuffle(true));
        let mut all = vec![4];
        while let Some(next) = pc.player.after(all[all.len() - 1]) {
            all.push(next);
        }
        assert!(!all.is_sorted());
        all.sort_unstable();
        assert!(all.into_iter().eq(0..30));
        pc.tune(Tune::Shuffle(false));
        assert_eq!(pc.player.next(false), Some(5));
        pc.tune(Tune::Repeat(Repeat::One));
        assert_eq!(pc.player.next(false), Some(4));
        assert_eq!(pc.player.next(true), Some(5));
        pc.player.kept.index = Some(29);
        assert_eq!(pc.player.next(true), Some(0));
        pc.tune(Tune::Repeat(Repeat::Off));
        assert_eq!(pc.player.next(true), None);
        assert!(!pc.player.sound().unwrap().can.contains(&Press::Next));
    }

    #[tokio::test]
    async fn a_song_can_go_from_the_list_also_the_one_that_is_on() {
        let mut pc = Pc::new();
        let songs = ["1.wav", "2.wav", "3.wav"].map(|name| pc.song(name, 5.0));
        pc.add(&songs).await;
        pc.tune(Tune::Jump { index: 1 });
        pc.tune(Tune::Drop { index: 0 });
        assert_eq!(pc.music().index, Some(0));
        assert!(pc.music().is_playing);
        pc.tune(Tune::Drop { index: 0 });
        let music = pc.music();
        assert!(music.is_playing && music.now.unwrap().from == songs[2]);
        pc.tune(Tune::Drop { index: 0 });
        assert!(pc.player.sound().is_none() && !pc.music().is_playing);
        assert!(
            pc.player
                .tune((1, 1), Tune::Drop { index: 0 })
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn it_is_all_there_the_next_time_and_silent() {
        let mut pc = Pc::new();
        let song = pc.song("1.wav", 5.0);
        pc.add(std::slice::from_ref(&song)).await;
        let mut bands = vec![0.0; equal::BANDS];
        bands[2] = 6.0;
        pc.tune(Tune::Bands(bands.clone()));
        pc.tune(Tune::Speed(1.5));
        pc.player.press(Press::Play);
        pc.until("it is heard", is_heard).await;
        let Pc { folder, player, .. } = pc;
        drop(player);
        let pc = Pc::with(folder);
        let music = pc.music();
        assert_eq!(music.now.unwrap().from, song);
        assert!(!music.is_playing);
        assert_eq!((music.bands, music.speed), (bands, 1.5));
        assert!(Path::new(&song).exists());
    }

    #[tokio::test]
    async fn what_makes_no_sense_changes_nothing() {
        let mut pc = Pc::new();
        let wrong = [
            Tune::Speed(9.0),
            Tune::Bands(vec![1.0]),
            Tune::Bands(vec![f32::NAN; equal::BANDS]),
            Tune::Jump { index: 0 },
            Tune::Play {
                list: Vec::new(),
                from: 0,
            },
        ];
        let before = pc.player.kept.clone();
        for wrong in wrong {
            assert!(pc.player.tune((1, 1), wrong).unwrap().is_some());
        }
        assert_eq!(pc.player.kept, before);
    }

    #[test]
    fn a_station_says_who_and_what_as_one() {
        let said = song("Nujabes - Feather - Live");
        assert_eq!(
            (said.by.as_str(), said.title.as_str()),
            ("Nujabes", "Feather - Live")
        );
        assert_eq!(song("News at nine").title, "News at nine");
    }
}
