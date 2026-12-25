//! How Windows writes days, hours, units and money. It counts until the user picks something else.
#![allow(unsafe_code)]

use std::collections::BTreeMap;
use std::thread;
use std::time::Duration;

use shared::Home;
use shared::parts::Unit;
use tokio::sync::mpsc::UnboundedSender;
use windows::System::UserProfile::GlobalizationPreferences;
use windows_registry::CURRENT_USER;
use windows_sys::Win32::System::Registry::{REG_NOTIFY_CHANGE_LAST_SET, RegNotifyChangeKeyValue};

use crate::room::News;
use crate::settings::{
    ALL_DAY, CELSIUS, DATES, DAY_FIRST, DEGREES, DISTANCE, FAHRENHEIT, HOURS, KILOMETRES, MILES,
    MONDAY, MONTH_FIRST, SATURDAY, SUNDAY, TWELVE, WEEK, WEIGHT, YEAR_FIRST,
};

const KEY: &str = r"Control Panel\International";
const PLACE: &str = r"Control Panel\International\Geo";
/// It writes several things in a row.
const TOGETHER: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// What each of these settings is, by its id.
    pub chosen: BTreeMap<String, String>,
    /// Such as `EUR`.
    pub coin: Option<String>,
}

impl Region {
    /// A test sees the same on every PC.
    pub fn of(home: &Home) -> Self {
        if home.is_the_usual() {
            Self::now()
        } else {
            Self::read(|_| None, None)
        }
    }

    fn now() -> Self {
        let says = |name: &str| {
            let key = if name == "Name" { PLACE } else { KEY };
            CURRENT_USER.open(key).ok()?.get_string(name).ok()
        };
        let coin = GlobalizationPreferences::Currencies().and_then(|all| all.GetAt(0));
        Self::read(says, coin.ok().map(|coin| coin.to_string()))
    }

    fn read(says: impl Fn(&str) -> Option<String>, coin: Option<String>) -> Self {
        let says = |name| says(name).unwrap_or_default();
        let is_american = says("iMeasure") == "1";
        let dates = says("sShortDate");
        let chosen = [
            (
                HOURS,
                // `HH 'h' mm` has 24 of them.
                match says("sShortTime").find(['H', 'h']) {
                    Some(at) if says("sShortTime")[at..].starts_with('h') => TWELVE,
                    _ => ALL_DAY,
                },
            ),
            (
                DATES,
                match dates.chars().find(|letter| "dMy".contains(*letter)) {
                    Some('M') => MONTH_FIRST,
                    Some('y') => YEAR_FIRST,
                    _ => DAY_FIRST,
                },
            ),
            (
                WEEK,
                // It counts from Monday.
                match says("iFirstDayOfWeek").as_str() {
                    "5" => SATURDAY,
                    "6" => SUNDAY,
                    _ => MONDAY,
                },
            ),
            (DEGREES, if is_american { FAHRENHEIT } else { CELSIUS }),
            (WEIGHT, if is_american { Unit::Lb } else { Unit::Kg }.word()),
            (
                DISTANCE,
                // The British have grams, and miles.
                match is_american || says("Name") == "GB" {
                    true => MILES,
                    false => KILOMETRES,
                },
            ),
        ];
        let chosen = chosen.map(|(id, is)| (id.to_owned(), is.to_owned()));
        Self {
            chosen: chosen.into(),
            coin,
        }
    }
}

/// Tells the brain when the user changes it in Windows. Without it, that shows the next time.
pub fn watch(home: &Home, say: UnboundedSender<News>) {
    let Some(key) = home
        .is_the_usual()
        .then(|| CURRENT_USER.open(KEY).ok())
        .flatten()
    else {
        return;
    };
    thread::spawn(move || {
        loop {
            // SAFETY: the key is ours and stays open. It waits right here, so there is no event.
            let changed = unsafe {
                RegNotifyChangeKeyValue(
                    key.as_raw(),
                    1,
                    REG_NOTIFY_CHANGE_LAST_SET,
                    std::ptr::null_mut(),
                    0,
                )
            };
            thread::sleep(TOGETHER);
            if changed != 0 || say.send(News::Windows(Region::now())).is_err() {
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(says: &[(&str, &str)]) -> Vec<String> {
        let said = |name: &str| {
            let one = says.iter().find(|(id, _)| *id == name);
            one.map(|(_, is)| (*is).to_owned())
        };
        let region = Region::read(said, None);
        for (id, is) in &region.chosen {
            let setting = crate::settings::find(id).unwrap();
            assert!(setting.fits(&setting.value(is)), "{id} {is}");
        }
        region.chosen.into_values().collect()
    }

    // By their ids: dates, degrees, distance, hours, week, weight.
    #[test]
    fn it_is_as_windows_writes_it() {
        let american = [
            ("sShortDate", "M/d/yyyy"),
            ("sShortTime", "h:mm tt"),
            ("iFirstDayOfWeek", "6"),
            ("iMeasure", "1"),
            ("Name", "US"),
        ];
        let is = [MONTH_FIRST, FAHRENHEIT, MILES, TWELVE, SUNDAY, "lb"];
        assert_eq!(read(&american), is);
        let british = [
            ("sShortDate", "dd/MM/yyyy"),
            ("sShortTime", "HH:mm"),
            ("iFirstDayOfWeek", "0"),
            ("iMeasure", "0"),
            ("Name", "GB"),
        ];
        let is = [DAY_FIRST, CELSIUS, MILES, ALL_DAY, MONDAY, "kg"];
        assert_eq!(read(&british), is);
        let canadian = [("sShortDate", "yyyy-MM-dd"), ("sShortTime", "HH 'h' mm")];
        let is = [YEAR_FIRST, CELSIUS, KILOMETRES, ALL_DAY, MONDAY, "kg"];
        assert_eq!(read(&canadian), is);
        assert_eq!(read(&[])[0], DAY_FIRST);
    }
}
