//! Food and workouts.

use std::collections::BTreeMap;

use jiff::civil::Date;
use shared::parts::{
    Amounts, Eaten, Exercise, FoodDay, FoodGoal, FoodKind, Heavy, Kept, Lifted, Planned, Weight,
};

use super::set::{Keeps, Of, Set, is_path, is_same};

const AMOUNTS: [&str; 4] = ["calories", "protein", "carbs", "fat"];
const PLAN: &str = "plan";

fn weight(of: &Of) -> Option<Heavy> {
    Heavy::read(of.set.one("weight")?, of.unit)
}

fn amounts(set: &Set) -> Amounts {
    let [calories, protein, carbs, fat] = AMOUNTS.map(|name| set.number(name).unwrap_or(0.0));
    Amounts {
        calories,
        protein,
        carbs,
        fat,
    }
}

fn put_amounts(set: Set, amounts: &Amounts) -> Set {
    // One digit after the point is more than a label says.
    let of = [
        amounts.calories,
        amounts.protein,
        amounts.carbs,
        amounts.fat,
    ];
    let all = AMOUNTS.into_iter().zip(of);
    all.fold(set, |set, (name, much)| {
        set.put(name, (much * 10.0).round() / 10.0)
    })
}

impl Keeps for FoodKind {
    const PATH: &'static [&'static str] = &["food", "foods"];
    const NAMES: &'static [&'static str] =
        &["name", "serving", "calories", "protein", "carbs", "fat"];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            name: of.set.name("name")?,
            serving: of.set.own("serving").unwrap_or_default(),
            amounts: amounts(of.set),
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("name", &self.name)
            .put("serving", &self.serving);
        (put_amounts(set, &self.amounts), None)
    }
}

impl Keeps for Eaten {
    const PATH: &'static [&'static str] = &["food", "eaten"];
    const NAMES: &'static [&'static str] = &[
        "food", "meal", "servings", "calories", "protein", "carbs", "fat",
    ];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            day: of.day?,
            meal: of.set.choice("meal").unwrap_or(shared::parts::Meal::Snack),
            food: of.set.name("food")?,
            servings: of.set.number("servings").unwrap_or(1.0),
            amounts: amounts(of.set),
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("food", &self.food)
            .choose("meal", Some(self.meal))
            .put("servings", self.servings);
        (put_amounts(set, &self.amounts), Some(self.day))
    }
}

impl Keeps for Planned {
    const PATH: &'static [&'static str] = &["food", "plan"];
    const NAMES: &'static [&'static str] = &["what", "meal"];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            day: of.day?,
            meal: of.set.choice("meal").unwrap_or(shared::parts::Meal::Dinner),
            what: of.set.name("what")?,
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("what", &self.what)
            .choose("meal", Some(self.meal));
        (set, Some(self.day))
    }
}

impl Keeps for FoodGoal {
    const PATH: &'static [&'static str] = &["food", "goal"];
    const NAMES: &'static [&'static str] = &AMOUNTS;

    fn read(of: &Of) -> Option<Self> {
        let amounts = amounts(of.set);
        (amounts != Amounts::default()).then_some(Self { amounts })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        (put_amounts(Set::default(), &self.amounts), None)
    }
}

impl Keeps for Exercise {
    const PATH: &'static [&'static str] = &["workout", PLAN];
    const NAMES: &'static [&'static str] =
        &["name", "routine", "on", "sets", "reps", "to", "weight"];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            name: of.set.name("name")?,
            routine: of.set.own("routine"),
            on: of.set.choice("on"),
            sets: of.set.read("sets").unwrap_or(1),
            reps: of.set.read("reps").unwrap_or(1),
            reps_to: of.set.read("to"),
            weight: weight(of),
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("name", &self.name)
            .maybe("routine", self.routine.as_ref())
            .choose("on", self.on)
            .put("sets", self.sets)
            .put("reps", self.reps)
            .maybe("to", self.reps_to)
            .maybe("weight", self.weight);
        (set, None)
    }
}

/// Each exercise is a section, as in `tatl workout bench reps=12 weight=60`.
impl Keeps for Lifted {
    const PATH: &'static [&'static str] = &["workout"];
    const NAMES: &'static [&'static str] = &["reps", "weight"];

    fn read(of: &Of) -> Option<Self> {
        Some(Self {
            day: of.day?,
            name: of.at.last()?.clone(),
            reps: of.set.read("reps")?,
            weight: weight(of),
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        let set = Set::default()
            .put("reps", self.reps)
            .maybe("weight", self.weight);
        (set, Some(self.day))
    }

    fn path(&self) -> Vec<String> {
        vec![Self::PATH[0].into(), self.name.clone()]
    }

    fn is_at(place: &[String]) -> bool {
        place.len() == 2 && is_same(&place[0], Self::PATH[0]) && !is_same(&place[1], PLAN)
    }
}

impl Keeps for Weight {
    const PATH: &'static [&'static str] = &["weight"];
    const NAMES: &'static [&'static str] = &["weight"];

    fn read(of: &Of) -> Option<Self> {
        let text = of.set.one("weight").or(of.set.text.as_deref())?;
        Some(Self {
            day: of.day?,
            weight: Heavy::read(text, of.unit)?,
        })
    }

    fn write(&self, _: u8) -> (Set, Option<Date>) {
        (Set::text(self.weight), Some(self.day))
    }

    fn is_at(place: &[String]) -> bool {
        is_path(place, Self::PATH)
    }
}

/// Why it can't be one. Its section would be the plan's.
pub fn is_exercise(name: &str) -> Result<(), String> {
    if is_same(name, PLAN) {
        return Err("An exercise can't be called plan, since that is where the plan is".into());
    }
    Ok(())
}

pub fn added_up(eaten: &[Kept<Eaten>]) -> Vec<FoodDay> {
    let mut days: BTreeMap<Date, Amounts> = BTreeMap::new();
    for Kept { is, .. } in eaten {
        let day = days.entry(is.day).or_default();
        day.calories += is.amounts.calories;
        day.protein += is.amounts.protein;
        day.carbs += is.amounts.carbs;
        day.fat += is.amounts.fat;
    }
    let days = days.into_iter();
    days.map(|(day, amounts)| FoodDay { day, amounts })
        .collect()
}

/// The first time, when it was lifted as often again.
pub fn best(lifted: &[Kept<Lifted>]) -> Vec<Lifted> {
    let mut best: Vec<Lifted> = Vec::new();
    for Kept { is, .. } in lifted {
        let heavy = |one: &Lifted| (one.weight.map_or(0.0, Heavy::kilos), one.reps);
        match best.iter_mut().find(|one| is_same(&one.name, &is.name)) {
            Some(one) if heavy(is) > heavy(one) => *one = is.clone(),
            Some(_) => {}
            None => best.push(is.clone()),
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use shared::parts::Unit;

    use super::*;

    fn kg(much: f64) -> Heavy {
        let unit = Unit::Kg;
        Heavy { much, unit }
    }

    fn lifted(name: &str, reps: u32, weight: f64) -> Kept<Lifted> {
        Kept {
            id: "a".into(),
            is: Lifted {
                day: date(2026, 1, 5),
                name: name.into(),
                reps,
                weight: Some(kg(weight)),
            },
        }
    }

    #[test]
    fn the_best_is_the_heaviest_and_then_the_most() {
        let all = [
            lifted("Bench", 12, 50.0),
            lifted("bench", 5, 60.0),
            lifted("Bench", 8, 60.0),
            lifted("Squat", 1, 100.0),
        ];
        let best = best(&all);
        assert_eq!(best.len(), 2);
        assert_eq!((best[0].reps, best[0].weight), (8, Some(kg(60.0))));
        // More pounds aren't more.
        let mut pounds = lifted("Squat", 5, 200.0);
        pounds.is.weight = Heavy::read("200 lb", Unit::Kg);
        let [pounds, kilos] = [pounds, lifted("Squat", 1, 100.0)];
        assert_eq!(super::best(&[pounds, kilos])[0].weight, Some(kg(100.0)));
    }

    #[test]
    fn a_line_typed_in_tatl_is_a_set_of_that_exercise() {
        let set = Set::default().put("reps", 12).put("weight", "62,5");
        let at = ["workout".to_owned(), "bench".to_owned()];
        assert!(Lifted::is_at(&at) && !Lifted::is_at(&at[..1]));
        assert!(!Lifted::is_at(&["workout".into(), "Plan".into()]));
        let of = Of {
            set: &set,
            day: Some(date(2026, 1, 5)),
            at: &at,
            digits: 2,
            unit: Unit::Lb,
        };
        let read = Lifted::read(&of).unwrap();
        let pounds = Heavy::read("62.5 lb", Unit::Kg);
        assert_eq!((read.name.as_str(), read.weight), ("bench", pounds));
        assert_eq!(read.write(2).0.one("weight"), Some("62.5 lb"));
        assert!(is_exercise("PLAN").is_err() && is_exercise("Plank").is_ok());
    }
}
