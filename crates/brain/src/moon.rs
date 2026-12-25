//! Where the moon is, worked out here: no forecast says it. Good to a few minutes, by the short
//! series in the Astronomical Almanac and in Meeus' Astronomical Algorithms.

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use shared::see::Moon;

/// Between two looks at how high it is.
const STEP: SignedDuration = SignedDuration::from_mins(10);
/// It is seen to rise when its middle is this high: it is near, and air bends its light.
const RISES_AT: f64 = 0.125;
/// Noon of the first day of 2000, in seconds since 1970. All of this counts from there.
const NOON_2000: f64 = 946_728_000.0;

/// Over one day, on the clock of that place.
pub fn on(day: Date, zone: &TimeZone, north: f64, east: f64) -> Option<Moon> {
    let begins = zone.to_timestamp(day.to_datetime(Time::midnight())).ok()?;
    let ends = zone.to_timestamp(day.tomorrow().ok()?.to_datetime(Time::midnight()));
    let ends = ends.ok()?;
    let noon = zone.to_timestamp(day.at(12, 0, 0, 0)).ok()?;
    let mut moon = Moon {
        phase: phase(noon),
        rise: None,
        set: None,
    };
    let (mut at, mut was) = (begins, height(begins, north, east));
    while at < ends {
        let next = at.checked_add(STEP).ok()?;
        let is = height(next, north, east);
        if (was < 0.0) != (is < 0.0) {
            let far = STEP.as_secs_f64() * was / (was - is);
            let when = at.checked_add(SignedDuration::from_secs(far as i64)).ok()?;
            let when = zone.to_datetime(when);
            let crossed = if is < 0.0 {
                &mut moon.set
            } else {
                &mut moon.rise
            };
            if when.date() == day {
                crossed.get_or_insert(when.time());
            }
        }
        (at, was) = (next, is);
    }
    Some(moon)
}

/// Days since then, and centuries.
fn since_2000(at: Timestamp) -> (f64, f64) {
    let days = (at.as_second() as f64 - NOON_2000) / 86_400.0;
    (days, days / 36_525.0)
}

fn sin(degrees: f64) -> f64 {
    degrees.to_radians().sin()
}

/// How far it is from new to new.
fn phase(at: Timestamp) -> f64 {
    let (_, t) = since_2000(at);
    let from_sun = 297.850_192 + 445_267.111_403 * t;
    let sun = 357.529_109 + 35_999.050_291 * t;
    let moon = 134.963_396 + 477_198.867_506 * t;
    let apart = from_sun + 6.289 * sin(moon) - 2.100 * sin(sun)
        + 1.274 * sin(2.0 * from_sun - moon)
        + 0.658 * sin(2.0 * from_sun)
        + 0.214 * sin(2.0 * moon)
        + 0.110 * sin(from_sun);
    apart.rem_euclid(360.0) / 360.0
}

/// How far along the sun's path it is, and how far above it, in degrees.
fn place(t: f64) -> (f64, f64) {
    let along = 218.32 + 481_267.881 * t + 6.29 * sin(135.0 + 477_198.87 * t)
        - 1.27 * sin(259.3 - 413_335.36 * t)
        + 0.66 * sin(235.7 + 890_534.22 * t)
        + 0.21 * sin(269.9 + 954_397.74 * t)
        - 0.19 * sin(357.5 + 35_999.05 * t)
        - 0.11 * sin(186.5 + 966_404.03 * t);
    let above = 5.13 * sin(93.3 + 483_202.02 * t) + 0.28 * sin(228.2 + 960_400.89 * t)
        - 0.28 * sin(318.3 + 6_003.15 * t)
        - 0.17 * sin(217.6 - 407_332.21 * t);
    (along.rem_euclid(360.0), above)
}

/// In degrees above where it rises and sets.
fn height(at: Timestamp, north: f64, east: f64) -> f64 {
    let (days, t) = since_2000(at);
    let (along, above) = place(t);
    let (along, above) = (along.to_radians(), above.to_radians());
    let tilt = (23.439 - 0.013 * t).to_radians();
    let x = above.cos() * along.cos();
    let y = tilt.cos() * above.cos() * along.sin() - tilt.sin() * above.sin();
    let z = tilt.sin() * above.cos() * along.sin() + tilt.cos() * above.sin();
    let turned = (280.460_618 + 360.985_647_366 * days + east).to_radians();
    let north = north.to_radians();
    let up = north.sin() * z + north.cos() * (x * turned.cos() + y * turned.sin());
    up.asin().to_degrees() - RISES_AT
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn at(when: &str) -> Timestamp {
        when.parse().unwrap()
    }

    /// Between two phases, the short way round.
    fn apart(one: f64, other: f64) -> f64 {
        let far = (one - other).rem_euclid(1.0);
        far.min(1.0 - far)
    }

    #[test]
    fn it_is_new_in_an_eclipse_of_the_sun_and_full_in_one_of_the_moon() {
        for new in ["2024-04-08T18:21:00Z", "2026-08-12T17:37:00Z"] {
            assert!(apart(phase(at(new)), 0.0) < 0.002, "{new}");
        }
        assert!(apart(phase(at("2025-03-14T06:55:00Z")), 0.5) < 0.002);
        // It grows before it is full.
        assert!((0.2..0.3).contains(&phase(at("2025-03-06T17:00:00Z"))));
    }

    #[test]
    fn it_is_where_the_books_have_it() {
        // Meeus, example 47.a.
        let (_, t) = since_2000(at("1992-04-12T00:00:00Z"));
        let (along, above) = place(t);
        assert!((along - 133.167).abs() < 0.4, "{along}");
        assert!((above + 3.229).abs() < 0.3, "{above}");
    }

    #[test]
    fn a_full_one_is_up_all_night_and_a_new_one_with_the_sun() {
        let zone = TimeZone::fixed(jiff::tz::offset(1));
        let munich = |day| on(day, &zone, 48.14, 11.58).unwrap();
        let hour = |time: Option<Time>| time.unwrap().hour();
        let full = munich(date(2025, 3, 14));
        assert!((17..=19).contains(&hour(full.rise)), "{full:?}");
        assert!((5..=7).contains(&hour(full.set)), "{full:?}");
        let new = munich(date(2026, 8, 12));
        assert!((3..=6).contains(&hour(new.rise)), "{new:?}");
        assert!((18..=21).contains(&hour(new.set)), "{new:?}");
    }

    #[test]
    fn far_in_the_north_it_can_be_up_for_days() {
        let zone = TimeZone::UTC;
        let days = (1..=28).filter_map(|day| on(date(2025, 12, day), &zone, 80.0, 15.0));
        let still = days.filter(|moon| moon.rise.is_none() && moon.set.is_none());
        assert!(still.count() > 5);
    }
}
