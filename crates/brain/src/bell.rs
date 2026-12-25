//! What a timer and a reminder sound like: two soft notes, made here.

use std::f64::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use shared::Home;

use crate::music::{Out, Pipe, RATE};

/// How high each note is, and when it begins, in seconds.
const NOTES: [(f64, f64); 2] = [(659.26, 0.0), (880.0, 0.22)];
const SECONDS: f64 = 1.8;
const LOUD: f64 = 0.3;
/// While the speakers still have something.
const REST: Duration = Duration::from_millis(700);
const WAITS: Duration = Duration::from_millis(20);

pub struct Bell {
    pipe: Arc<Pipe>,
    out: Arc<Out>,
    /// Which time it is, so that only the last one turns it off.
    count: Arc<AtomicU64>,
}

impl Bell {
    /// Only the user's own Bombers can be heard.
    pub fn new(home: &Home) -> Self {
        let pipe = Arc::new(Pipe::default());
        let out = Out::new(pipe.clone(), !home.is_the_usual(), |_| {});
        Self {
            pipe,
            out: Arc::new(out),
            count: Arc::default(),
        }
    }

    pub fn ring(&self, level: f64, speakers: &str) {
        if level <= 0.0 {
            return;
        }
        let time = self.count.fetch_add(1, Ordering::AcqRel) + 1;
        self.pipe.begin(time, false);
        self.pipe.level(level as f32);
        self.pipe.turn(true);
        self.out.speakers(speakers.into());
        self.out.turn(true);
        let (pipe, out, count) = (self.pipe.clone(), self.out.clone(), self.count.clone());
        thread::spawn(move || {
            let samples = notes();
            let mut left = &samples[..];
            while !left.is_empty() {
                let Some(wrote) = pipe.write(time, left) else {
                    return;
                };
                left = &left[wrote..];
                thread::sleep(WAITS);
            }
            thread::sleep(REST);
            if count.load(Ordering::Acquire) == time {
                pipe.turn(false);
                out.turn(false);
            }
        });
    }
}

fn notes() -> Vec<f32> {
    let all = 0..(f64::from(RATE) * SECONDS) as u32;
    all.flat_map(|n| {
        let at = f64::from(n) / f64::from(RATE);
        let notes = NOTES.iter().filter(|(_, begins)| at >= *begins);
        let sum: f64 = notes
            .map(|(high, begins)| {
                let since = at - begins;
                // It comes in without a click, and dies away like something that was struck.
                let loud = (since * 200.0).min(1.0) * (-since * 4.0).exp();
                let tone = (since * high * TAU).sin() + 0.25 * (since * high * 2.0 * TAU).sin();
                tone * loud
            })
            .sum();
        let ends = ((SECONDS - at) * 10.0).min(1.0);
        [(sum * LOUD * ends) as f32; 2]
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_are_soft_and_begin_and_end_in_silence() {
        let notes = notes();
        assert_eq!(notes.len(), (f64::from(RATE) * SECONDS) as usize * 2);
        assert!(notes.iter().all(|one| one.abs() < 0.75));
        assert!(notes.iter().any(|one| one.abs() > 0.1));
        assert!(notes[0].abs() < 0.01 && notes[notes.len() - 1].abs() < 0.01);
    }
}
