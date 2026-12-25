//! The ten-band equaliser.

use std::f32::consts::{PI, SQRT_2};

use super::RATE;

pub const BANDS: usize = 10;
/// The middle of each, in Hz.
const MIDDLES: [f32; BANDS] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];

pub struct Equal {
    gains: [f32; BANDS],
    filters: [Filter; BANDS],
    /// So that a band that is louder never makes it too loud for the speakers.
    before: f32,
}

#[derive(Clone, Copy, Default)]
struct Filter {
    now: [f32; 3],
    then: [f32; 2],
    /// For left and right.
    kept: [[f32; 2]; 2],
}

impl Default for Equal {
    fn default() -> Self {
        Self {
            gains: [0.0; BANDS],
            filters: [Filter::default(); BANDS],
            before: 1.0,
        }
    }
}

impl Equal {
    /// In decibels.
    pub fn set(&mut self, gains: [f32; BANDS]) {
        if gains == self.gains {
            return;
        }
        self.gains = gains;
        for ((filter, gain), middle) in self.filters.iter_mut().zip(gains).zip(MIDDLES) {
            filter.set(middle, gain);
        }
        let most = gains.into_iter().fold(0.0, f32::max);
        self.before = 10_f32.powf(-most / 20.0);
    }

    pub fn change(&mut self, samples: &mut [f32]) {
        if self.gains == [0.0; BANDS] {
            return;
        }
        for pair in samples.chunks_exact_mut(2) {
            for (side, sample) in pair.iter_mut().enumerate() {
                let mut now = *sample * self.before;
                for (filter, gain) in self.filters.iter_mut().zip(self.gains) {
                    if gain != 0.0 {
                        now = filter.change(side, now);
                    }
                }
                *sample = now;
            }
        }
    }
}

impl Filter {
    // From the Audio EQ Cookbook: a peak one octave wide.
    fn set(&mut self, middle: f32, gain: f32) {
        let loud = 10_f32.powf(gain / 40.0);
        let turn = 2.0 * PI * middle / RATE as f32;
        let wide = turn.sin() / (2.0 * SQRT_2);
        let all = 1.0 + wide / loud;
        let twice = -2.0 * turn.cos() / all;
        self.now = [
            (1.0 + wide * loud) / all,
            twice,
            (1.0 - wide * loud) / all,
        ];
        self.then = [twice, (1.0 - wide / loud) / all];
    }

    fn change(&mut self, side: usize, sample: f32) -> f32 {
        let kept = &mut self.kept[side];
        let new = self.now[0] * sample + kept[0];
        kept[0] = self.now[1] * sample - self.then[0] * new + kept[1];
        kept[1] = self.now[2] * sample - self.then[1] * new;
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::tests::tone;

    fn loud(high: f32, gains: [f32; BANDS]) -> f32 {
        let mut equal = Equal::default();
        equal.set(gains);
        let mut samples = tone(f64::from(high), RATE, 0.5);
        equal.change(&mut samples);
        let end = &samples[samples.len() / 2..];
        end.iter().fold(0.0, |most, one| most.max(one.abs())) / 0.5
    }

    #[test]
    fn a_band_changes_its_own_part_and_leaves_the_rest() {
        let mut gains = [0.0; BANDS];
        gains[5] = -12.0;
        assert!((loud(1_000.0, gains) - 0.25).abs() < 0.02);
        assert!(loud(62.0, gains) > 0.95);
    }

    #[test]
    fn louder_never_gets_too_loud() {
        let mut gains = [0.0; BANDS];
        gains[5] = 12.0;
        assert!((loud(1_000.0, gains) - 1.0).abs() < 0.02);
        assert!((loud(62.0, gains) - 0.25).abs() < 0.02);
    }

    #[test]
    fn with_every_band_at_nothing_it_is_as_it_was_made() {
        assert!((loud(440.0, [0.0; BANDS]) - 1.0).abs() < 0.001);
    }
}
