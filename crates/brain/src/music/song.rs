//! One song being played, on a thread of its own, until it ends or another takes its place.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use super::net::{Net, Said};
use super::pipe::Pipe;
use super::source::Source;
use super::stretch::Stretch;

/// The speakers have half a second, so this is soon enough to give them more.
const SOON: Duration = Duration::from_millis(20);
/// While it is paused nothing is needed until it is told.
const LATER: Duration = Duration::from_secs(3600);

pub enum Order {
    Seek(f64),
    Speed(f32),
    /// It goes on after a pause.
    Wake,
}

/// Each with the number of the song.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// From here on it is heard.
    Plays {
        song: u64,
        seconds: f64,
        length: Option<f64>,
        is_live: bool,
    },
    /// All of it is read. What comes next can come right after it.
    Read(u64),
    /// And heard.
    Ended(u64),
    Title(u64, String),
    /// A station is gone, and tried again.
    Lost(u64),
    Back(u64),
    Broke(u64, String),
}

pub struct Start {
    pub song: u64,
    pub from: String,
    pub seconds: f64,
    pub speed: f32,
}

pub struct Playing<S> {
    pub start: Start,
    pub pipe: Arc<Pipe>,
    pub orders: Receiver<Order>,
    pub net: Net,
    pub say: S,
}

enum End {
    /// Another took its place.
    Gone,
    Broke(String),
}

impl From<String> for End {
    fn from(why: String) -> Self {
        Self::Broke(why)
    }
}

struct Song<S> {
    song: u64,
    source: Source,
    stretch: Stretch,
    pipe: Arc<Pipe>,
    orders: Receiver<Order>,
    say: S,
    /// How far it is read, in seconds.
    seconds: f64,
    /// From which sample on it is where in the song, until that is heard.
    marks: VecDeque<(u64, f64)>,
}

impl<S: Fn(Heard) + Clone + Send + 'static> Playing<S> {
    pub fn play(self) {
        let (song, say) = (self.start.song, self.say.clone());
        if let Err(End::Broke(why)) = self.begin().and_then(Song::play) {
            say(Heard::Broke(song, why));
        }
    }

    fn begin(self) -> Result<Song<S>, End> {
        let Start {
            song,
            from,
            seconds,
            speed,
        } = self.start;
        let say = self.say.clone();
        let said = move |said| {
            say(match said {
                Said::Title(title) => Heard::Title(song, title),
                Said::Lost => Heard::Lost(song),
                Said::Back => Heard::Back(song),
            });
        };
        let mut source = Source::open(&from, &self.net, said)?;
        let from = (seconds > 0.0).then(|| source.seek(seconds)).flatten();
        // It would soon be ahead of what there is.
        let stretch = Stretch::new(if source.is_live { 1.0 } else { speed });
        let mut playing = Song {
            song,
            source,
            stretch,
            pipe: self.pipe,
            orders: self.orders,
            say: self.say,
            seconds: from.unwrap_or(0.0),
            marks: VecDeque::new(),
        };
        playing.mark();
        Ok(playing)
    }
}

impl<S: Fn(Heard)> Song<S> {
    fn play(mut self) -> Result<(), End> {
        loop {
            self.read()?;
            (self.say)(Heard::Read(self.song));
            if self.is_heard_out()? {
                (self.say)(Heard::Ended(self.song));
                return Ok(());
            }
        }
    }

    fn read(&mut self) -> Result<(), End> {
        let (mut samples, mut ready) = (Vec::new(), Vec::new());
        loop {
            self.listen(Duration::ZERO)?;
            samples.clear();
            ready.clear();
            let more = self.source.next(&mut samples)?;
            match more {
                Some(seconds) => {
                    self.seconds += seconds;
                    self.stretch.change(&samples, &mut ready);
                }
                None => self.stretch.finish(&mut ready),
            }
            let was_moved = self.write(&ready)?;
            if more.is_none() && !was_moved {
                return Ok(());
            }
        }
    }

    /// Whether it was moved in the meantime, and the rest of this dropped.
    fn write(&mut self, samples: &[f32]) -> Result<bool, End> {
        let mut rest = samples;
        while !rest.is_empty() {
            let wrote = self.pipe.write(self.song, rest).ok_or(End::Gone)?;
            rest = &rest[wrote..];
            self.tell();
            if !rest.is_empty() && self.listen(self.wait())? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// False when it was moved, and there is more to hear.
    fn is_heard_out(&mut self) -> Result<bool, End> {
        let end = self.pipe.written();
        loop {
            self.tell();
            if self.pipe.has_heard(end) {
                return Ok(true);
            }
            if self.listen(self.wait())? {
                return Ok(false);
            }
        }
    }

    fn wait(&self) -> Duration {
        if self.pipe.is_on() { SOON } else { LATER }
    }

    /// Whether it was moved.
    fn listen(&mut self, wait: Duration) -> Result<bool, End> {
        match self.orders.recv_timeout(wait) {
            Ok(Order::Seek(to)) => {
                let Some(seconds) = self.source.seek(to) else {
                    // It stays where it is, and says so.
                    self.mark();
                    return Ok(false);
                };
                self.pipe.skip(self.song);
                self.stretch.forget();
                self.seconds = seconds;
                self.marks.clear();
                self.mark();
                Ok(true)
            }
            Ok(Order::Speed(speed)) if !self.source.is_live => {
                self.stretch.speed(speed);
                self.mark();
                Ok(false)
            }
            Ok(Order::Speed(_) | Order::Wake) | Err(RecvTimeoutError::Timeout) => Ok(false),
            Err(RecvTimeoutError::Disconnected) => Err(End::Gone),
        }
    }

    fn mark(&mut self) {
        self.marks.push_back((self.pipe.written(), self.seconds));
    }

    /// Says where it is once that is heard.
    fn tell(&mut self) {
        let mut heard = None;
        while let Some((_, seconds)) = self
            .marks
            // The sample at the mark, and not the one before it.
            .pop_front_if(|(at, _)| self.pipe.has_heard(*at + 1))
        {
            heard = Some(seconds);
        }
        if let Some(seconds) = heard {
            (self.say)(Heard::Plays {
                song: self.song,
                seconds,
                length: self.source.length,
                is_live: self.source.is_live,
            });
        }
    }
}
