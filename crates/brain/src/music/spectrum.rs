//! How what is heard right now looks: bars from low to high.

use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use super::RATE;

pub const BARS: usize = 64;
/// How much of the sound one picture is made of.
pub const LONG: usize = 4096;
const LOWEST: f32 = 40.0;
const HIGHEST: f32 = 16_000.0;
/// In decibels, what an empty bar and a full one are.
const EMPTY: f32 = -66.0;
const FULL: f32 = -12.0;
/// How far a bar falls from one picture to the next. Up it goes at once.
const FALLS: f32 = 0.06;

pub struct Spectrum {
    fft: Arc<dyn Fft<f32>>,
    bars: Vec<f32>,
}

impl Default for Spectrum {
    fn default() -> Self {
        Self {
            fft: FftPlanner::new().plan_fft_forward(LONG),
            bars: vec![0.0; BARS],
        }
    }
}

impl Spectrum {
    /// From the last `LONG` samples. None when the bars are as they were.
    pub fn look(&mut self, samples: &[f32]) -> Option<Vec<f32>> {
        let fades = |n: usize| 0.5 - 0.5 * (2.0 * PI * n as f32 / LONG as f32).cos();
        let faded = samples.iter().enumerate();
        let mut waves: Vec<_> = faded
            .map(|(n, one)| Complex::new(one * fades(n), 0.0))
            .collect();
        waves.resize(LONG, Complex::default());
        self.fft.process(&mut waves);
        let new = (0..BARS).map(|bar| {
            let part = &waves[step(bar)..step(bar + 1).max(step(bar) + 1)];
            let most = part.iter().map(|wave| wave.norm()).fold(0.0, f32::max);
            // A full tone comes out as a quarter of them.
            let loud = 20.0 * (most * 4.0 / LONG as f32).max(1e-9).log10();
            // Music has less the higher it is, and looks empty there without this.
            let loud = loud + 0.25 * bar as f32;
            ((loud - EMPTY) / (FULL - EMPTY)).clamp(0.0, 1.0)
        });
        let new: Vec<f32> = new
            .zip(&self.bars)
            .map(|(new, old)| new.max(old - FALLS))
            .collect();
        if new == self.bars {
            return None;
        }
        self.bars = new.clone();
        Some(new)
    }
}

/// Where a bar begins. Each is as many times higher than the one before.
fn step(bar: usize) -> usize {
    let high = LOWEST * (HIGHEST / LOWEST).powf(bar as f32 / BARS as f32);
    (high * LONG as f32 / RATE as f32) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::tests::tone;

    fn one_side(high: f64) -> Vec<f32> {
        tone(high, RATE, 1.0)
            .chunks_exact(2)
            .take(LONG)
            .map(|pair| pair[0])
            .collect()
    }

    #[test]
    fn a_higher_tone_is_further_to_the_right() {
        let highest = |high| {
            let bars = Spectrum::default().look(&one_side(high)).unwrap();
            assert_eq!(bars.len(), BARS);
            let all = bars.iter().enumerate();
            all.max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0
        };
        let all = [100.0, 440.0, 2_000.0, 9_000.0].map(highest);
        assert!(all.is_sorted_by(|a, b| a < b), "{all:?}");
    }

    #[test]
    fn it_falls_slowly_and_then_says_nothing_more() {
        let mut spectrum = Spectrum::default();
        spectrum.look(&one_side(440.0)).unwrap();
        let silent = vec![0.0; LONG];
        let mut looks = 0;
        while let Some(bars) = spectrum.look(&silent) {
            looks += 1;
            assert!(looks < 40, "{bars:?}");
        }
        assert!(looks > 5);
    }
}
