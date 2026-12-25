//! Faster or slower, and just as high. It takes short pieces closer together or further apart,
//! each where it fits best on the one before.

use super::RATE;

/// Pairs of samples: a piece, how much of it lies over the next, and how far to look for a fit.
const PIECE: usize = RATE as usize * 40 / 1000;
const OVER: usize = RATE as usize * 10 / 1000;
const LOOKS: usize = RATE as usize * 14 / 1000;
/// Every so many are compared, which is enough to hear no seam.
const EVERY: usize = 4;

pub struct Stretch {
    speed: f32,
    held: Vec<f32>,
    /// The end of the last piece, for the next one to lie over.
    end: Vec<f32>,
    /// What is left of a step after whole pairs.
    rest: f64,
}

impl Stretch {
    pub fn new(speed: f32) -> Self {
        Self {
            speed,
            held: Vec::new(),
            end: Vec::new(),
            rest: 0.0,
        }
    }

    /// What it holds is still in the old one, and goes on in the new.
    pub fn speed(&mut self, speed: f32) {
        self.speed = speed;
    }

    pub fn forget(&mut self) {
        *self = Self::new(self.speed);
    }

    pub fn change(&mut self, samples: &[f32], to: &mut Vec<f32>) {
        if (self.speed - 1.0).abs() < 0.001 {
            self.finish(to);
            return to.extend_from_slice(samples);
        }
        self.held.extend_from_slice(samples);
        let step = f64::from(self.speed) * (PIECE - OVER) as f64;
        while self.held.len() >= (PIECE + LOOKS).max(step as usize + 1) * 2 {
            let from = self.fits() * 2;
            let piece = &self.held[from..from + PIECE * 2];
            self.end.resize(OVER * 2, 0.0);
            let (over, rest) = piece.split_at(OVER * 2);
            for (n, (new, old)) in over.iter().zip(&self.end).enumerate() {
                let share = (n / 2) as f32 / OVER as f32;
                to.push(new * share + old * (1.0 - share));
            }
            let (middle, end) = rest.split_at(rest.len() - OVER * 2);
            to.extend_from_slice(middle);
            self.end = end.to_vec();
            let step = step + self.rest;
            self.rest = step.fract();
            self.held.drain(..step as usize * 2);
        }
    }

    /// The last of the song.
    pub fn finish(&mut self, to: &mut Vec<f32>) {
        // The end of the last piece is also what is held first.
        let taken = self.end.len();
        to.append(&mut self.end);
        to.extend(self.held.drain(..).skip(taken));
        self.rest = 0.0;
    }

    fn fits(&self) -> usize {
        if self.end.is_empty() {
            return 0;
        }
        let like = |from: usize| {
            let there = self.held[from * 2..].chunks_exact(2).step_by(EVERY);
            let (mut same, mut loud) = (0.0, 1e-9);
            for (old, new) in self.end.chunks_exact(2).step_by(EVERY).zip(there) {
                let (old, new) = (old[0] + old[1], new[0] + new[1]);
                same += old * new;
                loud += new * new;
            }
            same / loud.sqrt()
        };
        let all = (0..LOOKS).step_by(2);
        all.map(|from| (from, like(from)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(0, |(from, _)| from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::tests::{pitch, tone};

    #[test]
    fn it_takes_less_or_more_time_and_sounds_as_high() {
        for speed in [0.5, 0.75, 1.0, 1.5, 2.0] {
            let mut stretch = Stretch::new(speed);
            let mut to = Vec::new();
            for part in tone(330.0, RATE, 3.0).chunks(2_304) {
                stretch.change(part, &mut to);
            }
            stretch.finish(&mut to);
            let long = to.len() as f32 / 2.0 / RATE as f32;
            assert!((long - 3.0 / speed).abs() < 0.1, "{speed}: {long}");
            assert!((pitch(&to) - 330.0).abs() < 4.0, "{speed}: {}", pitch(&to));
        }
    }
}
