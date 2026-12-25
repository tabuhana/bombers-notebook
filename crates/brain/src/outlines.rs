//! The shores, lakes and borders under the rain map. The file has the whole world, so nobody
//! hears where the user looks. `scripts/outlines.py` makes it and says how it is written.

use shared::see::{Outline, OutlineOf};

/// What it is in Astral's library, and the file in there.
pub const THING: &str = "weather/outlines";
pub const FILE: &str = "outlines.bin";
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

/// All of the file that can be seen there. A line goes on to its next point outside.
pub fn within(file: &[u8], map: Within) -> Vec<Outline> {
    // The other side of the date line is the same place a whole turn away.
    let turns = [-360.0, 0.0, 360.0].into_iter();
    let turns: Vec<f64> = turns
        .filter(|turn| map.west <= 180.0 + turn && map.east >= turn - 180.0)
        .collect();
    let mut found = Vec::new();
    let mut reads = Reads(file);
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
pub mod tests {
    use super::*;

    fn number(value: i64) -> Vec<u8> {
        let mut folded = if value < 0 { -value * 2 - 1 } else { value * 2 };
        let mut said = Vec::new();
        while folded > 127 {
            said.push((folded & 127 | 128) as u8);
            folded >>= 7;
        }
        said.push(folded as u8);
        said
    }

    /// One line, in degrees.
    pub fn file(of: u8, line: &[(i64, i64)]) -> Vec<u8> {
        let mut said = vec![of];
        said.extend(number(line.len() as i64));
        let mut before = (0, 0);
        for at in line {
            said.extend(number((at.0 - before.0) * FINE as i64));
            said.extend(number((at.1 - before.1) * FINE as i64));
            before = *at;
        }
        said
    }

    fn around(file: &[u8], north: f64, east: f64) -> Vec<Outline> {
        let map = Within {
            north: north + 2.0,
            south: north - 2.0,
            west: east - 2.0,
            east: east + 2.0,
        };
        within(file, map)
    }

    #[test]
    fn only_what_is_around_the_town_is_there_and_goes_on_to_the_next_point() {
        let mut all = file(0, &[(40, 0), (44, 0), (46, 0), (50, 0), (60, 0)]);
        all.extend(file(3, &[(-70, 100), (-71, 101)]));
        let found = around(&all, 45.0, 1.0);
        let points = vec![(0.25, 1.75), (0.25, 0.75), (0.25, 0.25), (0.25, -0.75)];
        let of = OutlineOf::Shore;
        assert_eq!(found, [Outline { of, points }]);
        assert_eq!(around(&all, -70.0, 100.0)[0].of, OutlineOf::Disputed);
        assert!(around(&all, 0.0, -35.0).is_empty());
        // Half a file is half the lines, never a wrong one.
        assert!(around(&all[..all.len() - 1], -70.0, 100.0).is_empty());
    }

    #[test]
    fn past_the_date_line_it_is_the_same_place() {
        let mut all = file(1, &[(-17, 179), (-18, 180)]);
        all.extend(file(1, &[(-18, -180), (-17, -179)]));
        let (one, other) = (around(&all, -17.0, 180.0), around(&all, -17.0, -180.0));
        assert_eq!(one, other);
        assert_eq!(one[0].points, [(0.25, 0.5), (0.5, 0.75)]);
        assert_eq!(one[1].points, [(0.5, 0.75), (0.75, 0.5)]);
    }
}
