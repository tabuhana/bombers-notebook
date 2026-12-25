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
use out::Out;
pub use pipe::Pipe;
use song::{Heard, Order, Playing, Start};
pub use spectrum::{BARS, Spectrum};

/// What everything is played at.
const RATE: u32 = 48_000;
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

    pub fn is_playing(&self) -> bool {
        self.now.is_playing
    }

    /// From 0 to 1.
    pub fn level(&self, level: f64) {
        self.deck.pipe.level(level as f32);
    }

    pub fn speakers(&self, id: String) {
        self.deck.out.speakers(id);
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
                self.kept.list = list;
                self.put_in_order();
                self.play(from, 0.0);
                self.put_in_order();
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
            Tune::Drop { index } => self.drop(index),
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
            // The last bit of the one before it is still heard.
            if let Some(song) = self.now.song {
                let say = self.say.clone();
                self.deck.runtime.spawn(async move {
                    sleep(REST).await;
                    let _ = say.send(News::Music(Word::Heard(Heard::Ended(song))));
                });
            }
        } else if self.now.song == Some(song) {
            self.now.trouble = Some(why);
            self.end();
        }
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

    fn drop(&mut self, index: usize) -> Trouble {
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
            (Some((_, place)), Some(now)) if place == index => {
                let next = self.next(false).unwrap_or(now);
                self.comes(next);
            }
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
