//! Makes everything the one rate Bombers plays at.

use std::f64::consts::PI;

use super::RATE;

/// How many of the old samples make each new one, before it has to be made longer.
const REACH: usize = 32;

pub struct Resample {
    up: usize,
    down: usize,
    /// For each place between two old samples, how much each old one around it counts.
    weights: Vec<Vec<f32>>,
    /// In pairs, left and right.
    held: Vec<f32>,
    /// Counted in new steps of `up`, from the first pair that is held.
    at: usize,
}

impl Resample {
    /// None when there is nothing to do.
    pub fn new(rate: u32) -> Option<Self> {
        if rate == RATE || rate == 0 {
            return None;
        }
        let shared = shared_by(rate, RATE);
        let (up, down) = ((RATE / shared) as usize, (rate / shared) as usize);
        // What the new rate can't hold has to go, or it comes back as a whistle.
        let keeps = (f64::from(RATE) / f64::from(rate)).min(1.0);
        let reach = (REACH as f64 / keeps).ceil() as usize;
        let weights = (0..up).map(|step| weights(step as f64 / up as f64, reach, keeps));
        Some(Self {
            up,
            down,
            weights: weights.collect(),
            held: vec![0.0; (reach / 2 - 1) * 2],
            at: 0,
        })
    }

    pub fn change(&mut self, samples: &[f32], to: &mut Vec<f32>) {
        self.held.extend_from_slice(samples);
        let reach = self.weights[0].len();
        loop {
            let first = self.at / self.up;
            let Some(around) = self.held.get(first * 2..(first + reach) * 2) else {
                break;
            };
            let (mut left, mut right) = (0.0, 0.0);
            for (weight, pair) in self.weights[self.at % self.up]
                .iter()
                .zip(around.chunks_exact(2))
            {
                left += weight * pair[0];
                right += weight * pair[1];
            }
            to.extend([left, right]);
            self.at += self.down;
        }
        let done = (self.at / self.up).min(self.held.len() / 2);
        self.held.drain(..done * 2);
        self.at -= done * self.up;
    }
}

fn weights(between: f64, reach: usize, keeps: f64) -> Vec<f32> {
    let half = reach as f64 / 2.0;
    let weight = |n: usize| {
        let away = n as f64 - (half - 1.0) - between;
        let wave = match away * PI * keeps {
            0.0 => 1.0,
            turn => turn.sin() / turn,
        };
        // Blackman's.
        let turn = PI * away / half;
        let fades = 0.42 + 0.5 * turn.cos() + 0.08 * (2.0 * turn).cos();
        if away.abs() > half { 0.0 } else { wave * fades }
    };
    let all: Vec<f64> = (0..reach).map(weight).collect();
    let sum: f64 = all.iter().sum();
    all.into_iter().map(|one| (one / sum) as f32).collect()
}

fn shared_by(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { shared_by(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::tests::{pitch, tone};

    #[test]
    fn a_tone_stays_as_long_as_high_and_as_loud() {
        for rate in [8_000, 22_050, 44_100, 96_000] {
            let mut resample = Resample::new(rate).unwrap();
            let mut to = Vec::new();
            for part in tone(440.0, rate, 1.0).chunks(998) {
                resample.change(part, &mut to);
            }
            let long = to.len() as f64 / 2.0 / f64::from(RATE);
            assert!((long - 1.0).abs() < 0.01, "{rate}: {long}");
            assert!((pitch(&to) - 440.0).abs() < 2.0, "{rate}: {}", pitch(&to));
            let middle = &to[to.len() / 4..to.len() / 2];
            let most = middle.iter().fold(0.0_f32, |most, one| most.max(one.abs()));
            assert!((most - 0.5).abs() < 0.01, "{rate}: {most}");
        }
    }

    #[test]
    fn what_is_too_high_for_it_goes() {
        let mut to = Vec::new();
        let mut resample = Resample::new(96_000).unwrap();
        resample.change(&tone(40_000.0, 96_000, 0.5), &mut to);
        let middle = &to[to.len() / 4..to.len() / 2];
        assert!(middle.iter().all(|one| one.abs() < 0.01));
    }

    #[test]
    fn the_same_rate_needs_nothing() {
        assert!(Resample::new(RATE).is_none());
    }
}
