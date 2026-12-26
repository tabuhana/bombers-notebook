//! The pre-built apps, with the real program and notes of their own.

mod installed;

use jiff::Zoned;
use jiff::civil::Date;
use shared::parts::{
    Account, Aim, BlockIs, Event, Habit, MOODS, Note, Order, Paid, Pen, Piece, Spot, Stroke, Write,
};
use shared::see::{See, Seen};
use shared::{Ask, Locking, Secret, Tell};

use installed::{Pc, Tool, says};

const PIN: &str = "pin-73519";

/// Until what is seen is as it should be.
fn until<T>(tool: &mut Tool, is: impl Fn(&Seen) -> Option<T>) -> T {
    loop {
        if let Some(found) = tool.seen.values().find_map(&is) {
            return found;
        }
        tool.next();
    }
}

fn write(tool: &mut Tool, all: Vec<Write>) -> Result<Vec<Option<String>>, String> {
    let wanted = tool.say(|n| Ask::Write { n, all });
    let mut made = Vec::new();
    loop {
        match tool.next() {
            Tell::Wrote { n, ids } if n == wanted => made = ids,
            Tell::Done { n, trouble } if n == wanted => return trouble.map_or(Ok(made), Err),
            _ => {}
        }
    }
}

fn event(name: &str, day: Date) -> Write {
    Write::New(Piece::Event(Event {
        name: name.into(),
        day,
        time: None,
        until: None,
        last_day: None,
        place: None,
        colour: None,
        every: None,
        ends: None,
        skips: Vec::new(),
    }))
}

fn today() -> Date {
    Zoned::now().date()
}

#[test]
fn what_is_written_shows_for_everyone_and_can_be_taken_back() {
    let pc = Pc::new();
    let (mut window, mut link) = (pc.window(), pc.link());
    let day = today();
    let see = See::Calendar { from: day, to: day };
    for tool in [&mut window, &mut link] {
        tool.say(|_| Ask::Sees(vec![see.clone()]));
    }
    let made = write(&mut window, vec![event("Dentist", day)]).unwrap();
    assert!(matches!(&made[..], [Some(_)]));
    let names = |seen: &Seen| match seen {
        Seen::Calendar(calendar) => Some(
            calendar
                .events
                .iter()
                .map(|one| one.is.name.clone())
                .collect::<Vec<_>>(),
        ),
        _ => None,
    };
    let has = |seen: &Seen| names(seen).filter(|names| names == &["Dentist"]);
    until(&mut link, has);
    let n = window.say(|n| Ask::TakeBack { n, again: false });
    assert_eq!(window.done(n).1, None);
    until(&mut link, |seen| names(seen).filter(Vec::is_empty));
}

#[test]
fn all_that_is_written_at_once_is_done_or_nothing_is() {
    let pc = Pc::new();
    let mut window = pc.window();
    let day = today();
    let account = Write::New(Piece::Account(Account {
        name: "Bank".into(),
        began: 10_000,
    }));
    let paid = Write::New(Piece::Paid(Paid {
        day,
        account: "Bank".into(),
        amount: -350,
        what_for: None,
        note: Some("Coffee".into()),
        to: None,
    }));
    let gone = Write::Remove {
        id: "nothing like it".into(),
    };
    let why = write(&mut window, vec![account.clone(), gone]).unwrap_err();
    says(Some(&why), "isn't there any more");
    write(&mut window, vec![account, paid]).unwrap();
    window.say(|_| Ask::Sees(vec![See::Money { from: day, to: day }]));
    let money = until(&mut window, |seen| match seen {
        Seen::Money(money) => Some(money.clone()),
        _ => None,
    });
    assert_eq!(money.accounts.len(), 1);
    assert_eq!((money.accounts[0].now, money.unread), (9_650, 0));
}

#[test]
fn a_habit_and_its_aim_are_made_together_and_each_day_is_counted() {
    let pc = Pc::new();
    let mut window = pc.window();
    let day = today();
    let habit = Write::New(Piece::Habit(Habit {
        name: "Water".into(),
        colour: None,
        unit: Some("glasses".into()),
    }));
    let aim = Write::New(Piece::Aim(Aim {
        habit: "#0".into(),
        from: day,
        amount: 4.0,
        is_most: false,
        steps: None,
    }));
    let tick = |count| Write::Tick {
        habit: "#0".into(),
        day,
        count: Some(count),
    };
    write(&mut window, vec![habit, aim, tick(1.0), tick(4.0)]).unwrap();
    window.say(|_| Ask::Sees(vec![See::Habits { from: day, to: day }]));
    let habits = until(&mut window, |seen| match seen {
        Seen::Habits(habits) => Some(habits.clone()),
        _ => None,
    });
    let water = &habits.habits[0];
    assert_eq!(
        (water.aims.len(), water.days.len(), water.streak),
        (1, 1, 1)
    );
    assert!(water.days[0].is_met && water.days[0].count == 4.0);
}

#[test]
fn a_link_follows_its_page_and_what_is_locked_is_nowhere() {
    let pc = Pc::new();
    let mut window = pc.window();
    let last = |page: Option<&str>| Spot {
        page: page.map(Into::into),
        order: Order::Last,
    };
    let page = |name: &str| {
        Write::Note(Note::NewPage {
            at: last(None),
            name: name.into(),
        })
    };
    let block = Write::Note(Note::Block {
        at: last(Some("#1")),
        text: "See [[Gifts]] soon".into(),
    });
    let made = write(&mut window, vec![page("Gifts"), page("Plans"), block]).unwrap();
    let (gifts, plans) = (made[0].clone().unwrap(), made[1].clone().unwrap());
    let rename = Note::Rename {
        page: gifts.clone(),
        name: "Presents".into(),
    };
    write(&mut window, vec![Write::Note(rename)]).unwrap();
    let both = vec![See::Page { id: plans.clone() }, See::Page { id: gifts }];
    window.say(|_| Ask::Sees(both));
    let texts = until(&mut window, |seen| match seen {
        Seen::Page(Some(page)) if page.id == plans => Some(page.blocks.clone()),
        _ => None,
    });
    assert_eq!(texts[0].is, BlockIs::Text("See [[Presents]] soon".into()));

    let felt = See::Moods {
        from: today(),
        to: today(),
    };
    let first = Locking::NewPin(Secret::new(PIN));
    let these = Locking::These([MOODS.to_owned()].into());
    for to in [first, these] {
        let pin = Some(Secret::new(PIN));
        let n = window.say(|n| Ask::Lock { n, pin, to });
        assert_eq!(window.done(n).1, None);
    }
    window.say(|_| Ask::Sees(vec![felt]));
    until(&mut window, |seen| {
        matches!(seen, Seen::Locked).then_some(())
    });
    let n = window.say(|n| Ask::TakeBack { n, again: false });
    says(window.done(n).1.as_ref(), "Open what is locked first");
}

#[test]
fn a_pages_details_are_changed_there_and_gone_when_empty() {
    let pc = Pc::new();
    let mut window = pc.window();
    let at = |page: Option<&str>| Spot {
        page: page.map(Into::into),
        order: Order::Last,
    };
    let says = |all: &[(&str, &[&str])]| -> Vec<(String, Vec<String>)> {
        let own = |values: &[&str]| values.iter().map(|value| (*value).into()).collect();
        all.iter()
            .map(|(name, values)| ((*name).into(), own(values)))
            .collect()
    };
    let page = Write::Note(Note::NewPage {
        at: at(None),
        name: "Trip".into(),
    });
    let details = |names| {
        Write::Note(Note::Details {
            at: at(Some("#0")),
            names,
        })
    };
    let tags = says(&[("Tags", &["sea", " ", "summer"]), ("Where", &[""])]);
    let made = write(&mut window, vec![page.clone(), details(tags)]).unwrap();
    let (page_id, block) = (made[0].clone().unwrap(), made[1].clone().unwrap());
    let id = page_id.clone();
    window.say(|_| Ask::Sees(vec![See::Page { id }]));
    let shows = |window: &mut Tool, wanted: &[BlockIs]| {
        until(window, |seen| match seen {
            Seen::Page(Some(page)) => {
                let blocks = page.blocks.iter().map(|block| &block.is);
                blocks.eq(wanted).then_some(())
            }
            _ => None,
        });
    };
    let two = BlockIs::Details(says(&[("Tags", &["sea", "summer"])]));
    shows(&mut window, &[two]);
    let change = |names| {
        let block = block.clone();
        vec![Write::Note(Note::SayDetails { block, names })]
    };
    let now = says(&[("Starts", &["10:00"]), ("Where", &["Bergen"])]);
    write(&mut window, change(now.clone())).unwrap();
    shows(&mut window, &[BlockIs::Details(now)]);
    for wrong in ["two words", "date", "Icon", "", "1st"] {
        let why = write(&mut window, change(says(&[(wrong, &["x"])]))).unwrap_err();
        assert!(why.contains("one word"), "{wrong}: {why}");
    }
    assert!(write(&mut window, vec![page, details(Vec::new())]).is_err());
    write(&mut window, change(says(&[("Where", &[" "])]))).unwrap();
    shows(&mut window, &[]);
}

#[test]
fn a_stroke_is_taken_away_and_what_was_drawn_after_it_stays() {
    let pc = Pc::new();
    let mut window = pc.window();
    let at = Spot {
        page: None,
        order: Order::Last,
    };
    let page = Write::Note(Note::NewPage {
        at,
        name: "Plans".into(),
    });
    let page = write(&mut window, vec![page]).unwrap()[0].clone().unwrap();
    window.say(|_| Ask::Sees(vec![See::Page { id: page.clone() }]));
    let stroke = |width: f32| Stroke {
        pen: Pen::Pen,
        colour: None,
        cover: 1.0,
        width,
        on: None,
        points: vec![1.0, 2.0, 0.5],
    };
    let strokes = vec![stroke(1.0), stroke(2.0), stroke(3.0)];
    let draw = Note::Draw {
        page: page.clone(),
        strokes,
    };
    write(&mut window, vec![Write::Note(draw)]).unwrap();
    let drawn = |many: usize| {
        move |seen: &Seen| match seen {
            Seen::Page(Some(page)) if page.strokes.len() == many => Some(page.strokes.clone()),
            _ => None,
        }
    };
    let three = until(&mut window, drawn(3));
    let undraw = Note::Undraw {
        page,
        strokes: vec![three[1].id.clone()],
    };
    write(&mut window, vec![Write::Note(undraw)]).unwrap();
    let two = until(&mut window, drawn(2));
    assert_eq!(two, [three[0].clone(), three[2].clone()]);
}

#[test]
fn a_bare_weight_is_what_the_user_picked_and_one_with_a_unit_stays() {
    let pc = Pc::new();
    let mut window = pc.window();
    let meant = |line: &str| See::Meant { line: line.into() };
    let (bare, kilos) = (meant("weight 160"), meant("weight 72.5 kg"));
    window.say(|_| Ask::Sees(vec![bare, kilos]));
    let has = |says: &'static str| {
        move |seen: &Seen| match seen {
            Seen::Meant(all) => all.iter().any(|one| one.says == says).then_some(()),
            _ => None,
        }
    };
    until(&mut window, has("Weight: 160 kg"));
    assert_eq!(window.does("weight lb"), None);
    until(&mut window, has("Weight: 160 lb"));
    until(&mut window, has("Weight: 72.5 kg"));
}

#[test]
fn a_game_gets_what_it_had_saved_in_the_old_bombers_unless_games_are_locked() {
    let pc = Pc::new();
    let folder = pc.file("old/games/pinball");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("saved.json"), r#"{"best":4200}"#).unwrap();
    // As the first thing that is ever asked, so it waits until all has come over.
    let mut window = pc.window();
    let asks = |window: &mut Tool, game: &str| {
        let game = game.to_owned();
        let wanted = window.say(|n| Ask::OldSaves { n, game });
        let mut found = None;
        loop {
            match window.next() {
                Tell::OldSaves { n, saves } if n == wanted => found = Some(saves),
                Tell::Done { n, trouble } if n == wanted => return (found, trouble),
                _ => {}
            }
        }
    };
    let (found, trouble) = asks(&mut window, "pinball");
    assert_eq!(found.unwrap()["saved"]["best"], 4200);
    assert_eq!(trouble, None);
    assert_eq!(asks(&mut window, "chess"), (None, None));

    let first = Locking::NewPin(Secret::new(PIN));
    let these = Locking::These([shared::GAMES.to_owned()].into());
    for to in [first, these] {
        let pin = Some(Secret::new(PIN));
        let n = window.say(|n| Ask::Lock { n, pin, to });
        assert_eq!(window.done(n).1, None);
    }
    let (found, trouble) = asks(&mut window, "pinball");
    assert!(found.is_none() && trouble.is_some());
}
