//! The shores, lakes and borders under the rain map. They come with Bombers, so nobody hears
//! where the user looks. `scripts/outlines.py` makes the file and says how it is written.

use shared::see::{Outline, OutlineOf};

const ALL: &[u8] = include_bytes!("../outlines.bin");
/// Parts of a degree.
const FINE: f64 = 500.0;
/// Of the map's width and height. Nobody sees less.
const SEEN: f64 = 10_000.0;

/// Between these degrees. `west` and `east` can be past the date line.
#[derive(Debug, Clone, Copy)]
pub struct Within {
    pub north: f64,
    pub south: f64,
    pub west: f64,
    pub east: f64,
}

struct Reads<'a>(&'a [u8]);

impl Reads<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (first, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(*first)
    }

    fn number(&mut self) -> Option<i64> {
        let mut folded = 0;
        for shift in (0..63).step_by(7) {
            let byte = self.byte()?;
            folded |= i64::from(byte & 127) << shift;
            if byte < 128 {
                return Some(if folded % 2 == 0 {
                    folded / 2
                } else {
                    -(folded / 2) - 1
                });
            }
        }
        None
    }

    fn line(&mut self) -> Option<(OutlineOf, Vec<(f64, f64)>)> {
        let of = match self.byte()? {
            0 => OutlineOf::Shore,
            1 => OutlineOf::Lake,
            2 => OutlineOf::Border,
            3 => OutlineOf::Disputed,
            _ => OutlineOf::Province,
        };
        let many = self.number()?;
        let (mut north, mut east) = (0, 0);
        let points = (0..many).map(|_| {
            north += self.number()?;
            east += self.number()?;
            Some((north as f64 / FINE, east as f64 / FINE))
        });
        Some((of, points.collect::<Option<_>>()?))
    }
}

/// All that can be seen there. A line goes on to its next point outside.
pub fn within(map: Within) -> Vec<Outline> {
    // The other side of the date line is the same place a whole turn away.
    let turns = [-360.0, 0.0, 360.0].into_iter();
    let turns: Vec<f64> = turns
        .filter(|turn| map.west <= 180.0 + turn && map.east >= turn - 180.0)
        .collect();
    let mut found = Vec::new();
    let mut reads = Reads(ALL);
    while let Some((of, line)) = reads.line() {
        for turn in &turns {
            let turned: Vec<_> = line.iter().map(|at| (at.0, at.1 + turn)).collect();
            seen(map, of, &turned, &mut found);
        }
    }
    found
}

fn seen(map: Within, of: OutlineOf, line: &[(f64, f64)], found: &mut Vec<Outline>) {
    let place = |at: (f64, f64)| {
        let across = (at.1 - map.west) / (map.east - map.west);
        let down = (map.north - at.0) / (map.north - map.south);
        let round = |part: f64| ((part * SEEN).round() / SEEN) as f32;
        (round(across), round(down))
    };
    let mut points = Vec::new();
    for two in line.windows(2) {
        let (a, b) = (two[0], two[1]);
        let is_out = a.0.max(b.0) < map.south
            || a.0.min(b.0) > map.north
            || a.1.max(b.1) < map.west
            || a.1.min(b.1) > map.east;
        if !is_out {
            if points.is_empty() {
                points.push(place(a));
            }
            points.push(place(b));
        } else if !points.is_empty() {
            let points = std::mem::take(&mut points);
            found.push(Outline { of, points });
        }
    }
    if !points.is_empty() {
        found.push(Outline { of, points });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn around(north: f64, east: f64) -> Vec<Outline> {
        within(Within {
            north: north + 1.5,
            south: north - 1.5,
            west: east - 2.0,
            east: east + 2.0,
        })
    }

    #[test]
    fn the_whole_file_is_read_and_every_line_is_on_the_earth() {
        let mut reads = Reads(ALL);
        let mut many = 0;
        while let Some((_, line)) = reads.line() {
            many += 1;
            assert!(line.len() > 1);
            let is_there = |at: &(f64, f64)| at.0.abs() <= 90.0 && at.1.abs() <= 180.0;
            assert!(line.iter().all(is_there));
        }
        assert!(reads.0.is_empty() && many > 30_000, "{many}");
    }

    #[test]
    fn a_town_has_what_is_around_it() {
        let has = |all: &[Outline], of| all.iter().any(|line| line.of == of);
        let geneva = around(46.2, 6.1);
        assert!(has(&geneva, OutlineOf::Border) && has(&geneva, OutlineOf::Lake));
        assert!(!has(&geneva, OutlineOf::Shore));
        assert!(has(&around(34.1, 74.8), OutlineOf::Disputed));
        assert!(around(0.0, -35.0).is_empty(), "it is only sea there");
    }

    #[test]
    fn past_the_date_line_it_is_the_same_place() {
        let (one, other) = (around(-17.0, 180.0), around(-17.0, -180.0));
        assert!(!one.is_empty());
        assert_eq!(one, other);
        let is_right = |line: &Outline| line.points.iter().any(|at| at.0 > 0.5);
        let is_left = |line: &Outline| line.points.iter().any(|at| at.0 < 0.5);
        assert!(one.iter().any(is_right) && one.iter().any(is_left));
    }
}
