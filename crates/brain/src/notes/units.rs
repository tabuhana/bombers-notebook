//! What a weight is in that was typed in `tatl` with only a number: what counted when it was
//! written. So changing the setting never makes sixty kilos out of sixty pounds.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use jiff::Timestamp;
use shared::parts::Unit;

#[derive(Debug, Default)]
pub struct Units {
    file: Option<PathBuf>,
    /// Each from then on. The first counts for what is older too.
    since: Vec<(Timestamp, Unit)>,
}

impl Units {
    pub fn open(folder: &Path) -> Self {
        let file = folder.join("weights.json");
        let said = fs::read(&file).ok();
        let since = said.and_then(|said| serde_json::from_slice(&said).ok());
        Self {
            file: Some(file),
            since: since.unwrap_or_default(),
        }
    }

    pub fn now(&self) -> Unit {
        self.since.last().map_or(Unit::Kg, |(_, unit)| *unit)
    }

    pub fn at(&self, written: SystemTime) -> Unit {
        let written = Timestamp::try_from(written).unwrap_or(Timestamp::UNIX_EPOCH);
        let mut before = self.since.iter().rev();
        let found = before.find(|(from, _)| *from <= written);
        found
            .or(self.since.first())
            .map_or(Unit::Kg, |(_, unit)| *unit)
    }

    pub fn becomes(&mut self, unit: Unit, at: SystemTime) {
        if self.since.last().is_some_and(|(_, last)| *last == unit) {
            return;
        }
        let at = Timestamp::try_from(at).unwrap_or(Timestamp::UNIX_EPOCH);
        self.since.push((at, unit));
        if let Some(file) = &self.file
            && let Ok(said) = serde_json::to_vec(&self.since)
        {
            let new = file.with_extension("new");
            // It still counts until Bombers is closed.
            let _ = fs::write(&new, said).and_then(|()| fs::rename(&new, file));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_number_stays_what_it_was_when_it_was_typed() {
        let folder = tempfile::tempdir().unwrap();
        let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        let mut units = Units::open(folder.path());
        assert_eq!((units.now(), units.at(at(5))), (Unit::Kg, Unit::Kg));
        for (unit, when) in [(Unit::Lb, 10), (Unit::Lb, 15), (Unit::Kg, 20)] {
            units.becomes(unit, at(when));
        }
        let units = Units::open(folder.path());
        assert_eq!(units.since.len(), 2);
        assert_eq!(units.now(), Unit::Kg);
        let were = [5, 12, 20, 25].map(|when| units.at(at(when)));
        assert_eq!(were, [Unit::Lb, Unit::Lb, Unit::Kg, Unit::Kg]);
    }
}
