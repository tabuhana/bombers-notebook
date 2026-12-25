//! Moods, and when they were felt.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use jiff::civil::Date;
use shared::Colour;
use shared::parts::{Feel, Felt, Kept, Mood};
use termina_core::handle;

use super::set::{Keeps, Of, Set, clock, time};

/// What stands for a mood that came with Bombers, until the user changes any of them.
const CAME: &str = "came-";

const FIRST: &[(&str, u32, &str, Feel)] = &[
    ("Anxious", 0x9b_7bc7, "😰", Feel::Bad),
    ("Angry", 0xe2_4b4b, "😠", Feel::Bad),
    ("Sad", 0x5c_79c7, "😢", Feel::Bad),
    ("Happy", 0xf6_c445, "😊", Feel::Good),
    ("Excited", 0xff_8a3d, "🤩", Feel::Good),
    ("Lonely", 0x83_91a6, "🥺", Feel::Bad),
    ("Scared", 0x6e_5aa8, "😨", Feel::Bad),
    ("Overwhelmed", 0xc0_65b0, "😵", Feel::Bad),
    ("Grateful", 0x5b_9e5b, "🙏", Feel::Good),
    ("Calm", 0x4c_a9a0, "😌", Feel::Good),
    ("Tired", 0xa9_a2c9, "😴", Feel::Neither),
    ("Bored", 0x9a_a7ae, "😐", Feel::Neither),
    ("Loved", 0xec_6a9c, "🥰", Feel::Good),
    ("Frustrated", 0xe8_743b, "😤", Feel::Bad),
    ("Confident", 0x2e_9e8f, "😎", Feel::Good),
    ("Hopeful", 0x6e_c6e6, "🌤️", Feel::Good),
    ("Proud", 0xe0_a93b, "🥹", Feel::Good),
    ("Playful", 0xf2_7bc4, "😜", Feel::Good),
];

pub fn first() -> Vec<Kept<Mood>> {
    let first = FIRST.iter();
    first
        .map(|(name, colour, face, feel)| Kept {
            id: format!("{CAME}{}", name.to_lowercase()),
            is: Mood {
                name: (*name).into(),
                colour: Colour(*colour),
                face: (*face).into(),
                feel: *feel,
            },
        })
        .collect()
}

/// How many times each was felt, the most first. Of as many, the one that is first anyway.
pub fn most(moods: &[Kept<Mood>], felt: &[Kept<Felt>]) -> Vec<(String, u32)> {
    let mut times: BTreeMap<String, u32> = BTreeMap::new();
    for name in felt.iter().flat_map(|felt| &felt.is.moods) {
        *times.entry(handle(name)).or_default() += 1;
    }
    let of = |mood: &Kept<Mood>| times.get(&handle(&mood.is.name)).copied();
    let all = moods.iter();
    let mut most: Vec<_> = all
        .map(|mood| (mood.id.clone(), of(mood).unwrap_or(0)))
        .collect();
    most.sort_by_key(|(_, times)| Reverse(*times));
    most
}

pub fn came(id: &str) -> bool {
    id.starts_with(CAME)
}

impl Keeps for Mood {
    const PATH: &'static [&'static str] = &["moods", "kinds"];
    const NAMES: &'static [&'static str] = &["name", "colour", "face", "feel"];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            name: of.set.name("name")?,
            colour: of.set.read("colour").unwrap_or(Colour(0x9a_a7ae)),
            face: of.set.own("face").unwrap_or_default(),
            feel: of.set.choice("feel").unwrap_or(Feel::Neither),
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("name", &self.name)
            .put("colour", self.colour)
            .put("face", &self.face)
            .choose("feel", Some(self.feel));
        (set, None)
    }
}

impl Keeps for Felt {
    const PATH: &'static [&'static str] = &["moods"];
    const NAMES: &'static [&'static str] = &["mood", "time", "note"];

    fn read(of: &Of) -> Option<Self> {
        let mut moods = of.set.all("mood").to_vec();
        moods.extend(of.set.text.clone());
        let note = of.set.own("note");
        (!moods.is_empty() || note.is_some()).then_some(Self {
            day: of.day?,
            time: of.set.one("time").and_then(time),
            moods,
            note,
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put_all("mood", &self.moods)
            .maybe("time", self.time.map(clock))
            .maybe("note", self.note.as_ref());
        (set, Some(self.day))
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_line_from_tatl_and_one_of_bombers_are_both_felt() {
        let day = Some(date(2026, 1, 5));
        let read = |set: &Set| {
            Felt::read(&Of {
                set,
                day,
                at: &[],
                digits: 2,
                unit: shared::parts::Unit::Kg,
            })
        };
        assert_eq!(read(&Set::text("calm")).unwrap().moods, ["calm"]);
        let felt = Felt {
            day: date(2026, 1, 5),
            time: time("23:05"),
            moods: vec!["Calm".into(), "Tired".into()],
            note: Some("a = b\nand more".into()),
        };
        assert_eq!(read(&felt.write(2).0), Some(felt));
        assert!(read(&Set::default().put("colour", "red")).is_none());
        assert_eq!(first().len(), 18);
    }
}
