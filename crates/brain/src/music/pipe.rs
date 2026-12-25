//! What goes from the song to the speakers. The song is always a little ahead.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use super::RATE;
use super::equal::{BANDS, Equal};
use super::spectrum::LONG;

/// Half a second, in samples of both sides.
const HOLDS: usize = RATE as usize;
/// How much louder or quieter from one pair to the next: all of it in 20 ms, or it clicks.
const EASE: f32 = 50.0 / RATE as f32;
/// Gone in about 10 ms.
const FADES: f32 = 0.985;

/// Samples are counted from when it was made, both sides together.
pub struct Pipe {
    feed: Mutex<Feed>,
    out: Mutex<Out>,
    /// Nothing before this is heard any more.
    skip: AtomicU64,
    heard: AtomicU64,
    is_on: AtomicBool,
    level: AtomicU32,
    bands: [AtomicU32; BANDS],
    /// The last of what was heard, round and round.
    last: Vec<AtomicU32>,
    last_at: AtomicUsize,
}

struct Feed {
    to: HeapProd<f32>,
    written: u64,
    /// The one that may write.
    song: u64,
}

struct Out {
    from: HeapCons<f32>,
    level: f32,
    equal: Equal,
    /// The last pair that was heard.
    last: [f32; 2],
    /// Where one sound stops and another begins, how far apart they are. It fades, or it clicks.
    apart: [f32; 2],
}

impl Default for Pipe {
    fn default() -> Self {
        let (to, from) = HeapRb::new(HOLDS).split();
        Self {
            feed: Mutex::new(Feed {
                to,
                written: 0,
                song: 0,
            }),
            out: Mutex::new(Out {
                from,
                level: 0.0,
                equal: Equal::default(),
                last: [0.0; 2],
                apart: [0.0; 2],
            }),
            skip: AtomicU64::new(0),
            heard: AtomicU64::new(0),
            is_on: AtomicBool::new(false),
            level: AtomicU32::new(0),
            bands: Default::default(),
            last: (0..LONG).map(|_| AtomicU32::new(0)).collect(),
            last_at: AtomicUsize::new(0),
        }
    }
}

fn held<T>(one: &Mutex<T>) -> MutexGuard<'_, T> {
    one.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Pipe {
    /// From now on only this song is let in. What is in there already is still heard first if
    /// it comes after it.
    pub fn begin(&self, song: u64, is_after: bool) {
        let mut feed = held(&self.feed);
        feed.song = song;
        if !is_after {
            self.skip.store(feed.written, Ordering::Release);
        }
    }

    /// How many fitted. None once another song has begun.
    pub fn write(&self, song: u64, samples: &[f32]) -> Option<usize> {
        let mut feed = held(&self.feed);
        if feed.song != song {
            return None;
        }
        // Always both sides.
        let fits = (feed.to.vacant_len().min(samples.len())) & !1;
        let wrote = feed.to.push_slice(&samples[..fits]);
        feed.written += wrote as u64;
        Some(wrote)
    }

    /// Where the next sample goes.
    pub fn written(&self) -> u64 {
        held(&self.feed).written
    }

    /// Drops what this song wrote and nobody has heard.
    pub fn skip(&self, song: u64) {
        let feed = held(&self.feed);
        if feed.song == song {
            self.skip.store(feed.written, Ordering::Release);
        }
    }

    pub fn has_heard(&self, sample: u64) -> bool {
        self.heard.load(Ordering::Acquire) >= sample
    }

    pub fn turn(&self, is_on: bool) {
        self.is_on.store(is_on, Ordering::Release);
    }

    pub fn is_on(&self) -> bool {
        self.is_on.load(Ordering::Acquire)
    }

    pub fn level(&self, level: f32) {
        self.level.store(level.to_bits(), Ordering::Release);
    }

    pub fn bands(&self, bands: &[f32]) {
        for (to, band) in self.bands.iter().zip(bands) {
            to.store(band.to_bits(), Ordering::Release);
        }
    }

    /// The last `LONG` that were heard, both sides as one, before they were made quieter.
    pub fn last(&self) -> Vec<f32> {
        let at = self.last_at.load(Ordering::Acquire);
        let one = |n: usize| self.last[(at + n) % LONG].load(Ordering::Relaxed);
        (0..LONG).map(|n| f32::from_bits(one(n))).collect()
    }

    /// The speakers want this many more. What there isn't is silence.
    pub fn read(&self, to: &mut [f32]) {
        to.fill(0.0);
        // Only one at a time ever reads. While the speakers change it can be the one before.
        let Ok(mut out) = self.out.try_lock() else {
            return;
        };
        let out = &mut *out;
        let mut heard = self.heard.load(Ordering::Acquire);
        let behind = self.skip.load(Ordering::Acquire).saturating_sub(heard);
        heard += out.from.skip(behind as usize) as u64;
        let is_on = self.is_on();
        // Which pair doesn't go on from the one before it.
        let begins = (behind > 0).then_some(0);
        let mut ends = None;
        if is_on || out.level > 0.0 {
            let read = out.from.pop_slice(to);
            heard += read as u64;
            ends = (read < to.len()).then_some(read / 2);
            let load = |band: &AtomicU32| f32::from_bits(band.load(Ordering::Acquire));
            out.equal.set(std::array::from_fn(|n| load(&self.bands[n])));
            out.equal.change(&mut to[..read]);
        }
        self.heard.store(heard, Ordering::Release);
        let wanted = match is_on {
            true => f32::from_bits(self.level.load(Ordering::Acquire)),
            false => 0.0,
        };
        let mut at = self.last_at.load(Ordering::Acquire);
        for (n, pair) in to.chunks_exact_mut(2).enumerate() {
            let is_new = Some(n) == begins || Some(n) == ends;
            for ((sample, last), apart) in pair.iter_mut().zip(&mut out.last).zip(&mut out.apart) {
                *apart = if is_new {
                    *last - *sample
                } else {
                    *apart * FADES
                };
                *sample += *apart;
                *last = *sample;
            }
            let one = f32::midpoint(pair[0], pair[1]);
            self.last[at % LONG].store(one.to_bits(), Ordering::Relaxed);
            at = (at + 1) % LONG;
            out.level += (wanted - out.level).clamp(-EASE, EASE);
            for sample in pair {
                *sample = (*sample * out.level).clamp(-1.0, 1.0);
            }
        }
        self.last_at.store(at, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pipe: &Pipe, long: usize) -> Vec<f32> {
        let mut to = vec![9.0; long];
        pipe.read(&mut to);
        to
    }

    fn playing() -> Pipe {
        let pipe = Pipe::default();
        pipe.level(1.0);
        pipe.turn(true);
        pipe.begin(1, false);
        // So that it has come up already.
        read(&pipe, 4_000);
        pipe
    }

    #[test]
    fn it_is_silent_until_it_is_on_and_keeps_what_there_is() {
        let pipe = Pipe::default();
        pipe.level(1.0);
        pipe.begin(1, false);
        assert_eq!(pipe.write(1, &[0.5; 100]), Some(100));
        assert_eq!(read(&pipe, 40), [0.0; 40]);
        assert!(!pipe.has_heard(1));
        pipe.turn(true);
        assert!(read(&pipe, 40).iter().any(|one| *one > 0.0));
        assert!(pipe.has_heard(40) && !pipe.has_heard(41));
    }

    #[test]
    fn it_comes_and_goes_without_a_click() {
        let pipe = playing();
        pipe.write(1, &[1.0; 8_000]).unwrap();
        assert_eq!(read(&pipe, 10), [1.0; 10]);
        pipe.turn(false);
        let down = read(&pipe, 4_000);
        let steps = down.windows(3).map(|step| step[0] - step[2]);
        assert!(steps.fold(0.0, f32::max) < 0.002);
        assert_eq!(down[3_999], 0.0);
    }

    #[test]
    fn another_song_is_heard_at_once_and_the_one_after_it_after_it() {
        let pipe = playing();
        pipe.write(1, &[-0.5; 8_000]).unwrap();
        read(&pipe, 4_000);
        pipe.begin(2, false);
        assert_eq!(pipe.write(1, &[0.1; 100]), None);
        pipe.write(2, &[0.2; 4_000]).unwrap();
        pipe.begin(3, true);
        pipe.write(3, &[0.3; 4_000]).unwrap();
        let heard = read(&pipe, 12_000);
        let is = |at: usize, loud: f32| assert!((heard[at] - loud).abs() < 0.001, "{at}");
        is(3_999, 0.2);
        is(4_000, 0.3);
        is(7_999, 0.3);
        is(11_999, 0.0);
        // Neither the change nor the end is a jump.
        assert!((heard[0] + 0.5).abs() < 0.001);
        let ends = heard[7_990..].windows(3).map(|step| step[0] - step[2]);
        assert!(ends.fold(0.0, f32::max) < 0.01);
    }

    #[test]
    fn it_holds_only_so_much() {
        let pipe = playing();
        assert_eq!(pipe.write(1, &vec![0.0; HOLDS * 2]), Some(HOLDS));
        assert_eq!(pipe.write(1, &[0.0; 2]), Some(0));
    }
}
