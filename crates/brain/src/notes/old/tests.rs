use jiff::civil::date;
use serde_json::{Value, json};
use shared::parts::{Every, Feel, Felt, Heavy, Meal, Todo, Unit, Weekday};
use tempfile::TempDir;

use super::*;
use crate::notes::{fitness, habits_of, money_of, moods_of};

const TODAY: Date = date(2026, 6, 15);

/// An old Bombers with things of its own, and somewhere for the notes.
struct Pc {
    folder: TempDir,
    store: Option<Connection>,
}

impl Pc {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir_all(folder.path().join("old/apps")).unwrap();
        Self {
            folder,
            store: None,
        }
    }

    fn old(&self) -> PathBuf {
        self.folder.path().join("old")
    }

    fn notes(&self) -> PathBuf {
        self.folder.path().join("termina/termina.db")
    }

    fn beside(&self, name: &str) -> PathBuf {
        self.notes().with_file_name(name)
    }

    fn keeps(&self, app: &str, data: &Value) {
        let folder = self.old().join("apps").join(app);
        fs::create_dir_all(&folder).unwrap();
        let all = json!({ "state": { "data": data }, "version": 1 });
        fs::write(folder.join("state.json"), all.to_string()).unwrap();
    }

    fn saves(&self, file: &str, text: &str) {
        let file = self.old().join("games").join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn has(&self, games: &[&str], report: &mut Report) {
        let games = games.iter().map(|id| (*id).to_owned()).collect();
        are_here(&self.notes(), &games, report).unwrap();
    }

    fn saved(&self, game: &str) -> Value {
        json!(saves(self.notes().parent().unwrap(), game))
    }

    fn records(&mut self) -> &Connection {
        let folder = self.old().join("records");
        self.store.get_or_insert_with(|| {
            fs::create_dir_all(&folder).unwrap();
            let db = Connection::open(folder.join("records.db")).unwrap();
            db.execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA wal_autocheckpoint = 0;
                 CREATE TABLE schemas (id TEXT PRIMARY KEY, name TEXT);
                 CREATE TABLE records (n INTEGER PRIMARY KEY, id TEXT, schema TEXT, data TEXT,
                                       binned_at INTEGER);",
            )
            .unwrap();
            db
        })
    }

    fn record(&mut self, kind: &str, id: &str, data: &Value) {
        let db = self.records();
        let there = "INSERT OR IGNORE INTO schemas VALUES (?1, ?1)";
        db.execute(there, [kind]).unwrap();
        let new = "INSERT INTO records (id, schema, data) VALUES (?1, ?2, ?3)";
        db.execute(new, [id, kind, &data.to_string()]).unwrap();
    }

    fn brings(&self) -> Report {
        self.brings_all().0
    }

    fn brings_all(&self) -> (Report, Chosen) {
        let home = Home::new(self.folder.path().into()).unwrap();
        bring(&self.old(), &self.notes(), &Here::of(&home), TODAY).unwrap()
    }

    fn sees<T>(&self, look: impl FnOnce(&Book) -> Result<T, Trouble>) -> T {
        let things = Things::open(&self.notes()).unwrap();
        let book = Book {
            things: &things,
            lock: &Lock::default(),
            today: TODAY,
            coin: None,
            units: &Units::default(),
        };
        look(&book).unwrap()
    }

    fn felt(&self) -> Vec<Felt> {
        let felt = self.sees(|book| book.between::<Felt>(book.ever(), 2));
        felt.0.into_iter().map(|one| one.is).collect()
    }
}

fn count(report: &Report, what: &str) -> (u32, u32, u32, u32) {
    let count = report.all.get(what).cloned().unwrap_or_default();
    let nots = count.nots.values().sum();
    (count.found, count.came, count.was_over, nots)
}

fn moods() -> Value {
    json!({
        "moods": [
            { "id": 4, "name": "Happy", "color": "#F6C445", "emoji": "😊", "feel": "positive" },
            { "id": 30, "name": "In  between", "color": "#123ABC", "emoji": "🌤️" },
        ],
        "entries": {
            "2026-01-06": { "date": "2026-01-06", "logs": [
                { "id": 2, "moodIds": [30, 4], "time": "23:05", "note": "a = b\n\n[c] and, more" },
                { "id": 3, "moodIds": [11, 77], "time": "09:00", "note": "" },
            ]},
            "2026-01-05": { "date": "2026-01-05", "logs": [
                { "id": 1, "moodIds": [4], "note": "" },
            ]},
        },
        "nextId": 31,
    })
}

#[test]
fn moods_come_over_exactly_and_only_once() {
    let pc = Pc::new();
    pc.keeps("moods", &moods());
    let report = pc.brings();
    assert_eq!(count(&report, "moods"), (2, 2, 0, 0));
    assert_eq!(count(&report, "days written down"), (3, 3, 0, 0));
    assert!(report.unread.is_empty());

    let moods = || pc.sees(|book| book.all::<Mood>());
    let all = moods();
    let shown: Vec<_> = all.iter().map(|one| &one.is).collect();
    assert_eq!(shown.len(), 2, "and none of those Bombers comes with");
    assert_eq!(
        (shown[0].name.as_str(), shown[0].colour.0),
        ("Happy", 0xf6_c445)
    );
    assert_eq!(
        (shown[1].name.as_str(), shown[1].face.as_str()),
        ("In  between", "🌤️")
    );
    assert_eq!((shown[0].feel, shown[1].feel), (Feel::Good, Feel::Neither));

    let felt = pc.felt();
    let names: Vec<_> = felt
        .iter()
        .map(|one| (one.day.day(), one.moods.join("|")))
        .collect();
    let right = [(5, "Happy"), (6, "In  between|Happy"), (6, "Tired|mood 77")];
    assert_eq!(names, right.map(|(day, names)| (day, names.to_owned())));
    assert_eq!(felt[0].time, None);
    assert_eq!(felt[1].note.as_deref(), Some("a = b\n\n[c] and, more"));

    let most = pc.sees(|book| moods_of(book, book.ever())).most;
    let id = |n: usize| all[n].id.clone();
    assert_eq!(most, [(id(0), 2), (id(1), 1)]);

    let again = pc.brings();
    assert_eq!(count(&again, "days written down"), (3, 0, 3, 0));
    assert_eq!((again.came(), pc.felt().len(), moods().len()), (0, 3, 2));
}

#[test]
fn what_is_thrown_away_here_stays_away_and_what_is_new_there_comes() {
    let pc = Pc::new();
    let mut kept = moods();
    pc.keeps("moods", &kept);
    pc.brings();
    let first = pc
        .sees(|book| book.between::<Felt>(book.ever(), 2))
        .0
        .remove(0);
    let mut things = Things::open(&pc.notes()).unwrap();
    let id = first.id.parse().unwrap();
    things
        .change(SystemTime::now(), |turn| turn.delete(id))
        .unwrap();
    drop(things);
    kept["entries"]["2026-01-07"] =
        json!({ "date": "2026-01-07", "logs": [{ "id": 4, "moodIds": [4], "time": "10:00" }] });
    pc.keeps("moods", &kept);
    assert_eq!(count(&pc.brings(), "days written down"), (4, 1, 3, 0));
    let days: Vec<i8> = pc.felt().iter().map(|one| one.day.day()).collect();
    assert_eq!(days, [6, 6, 7]);
}

#[test]
fn records_count_before_the_file_and_the_newest_are_read_though_the_store_is_open() {
    let mut pc = Pc::new();
    pc.keeps("moods", &moods());
    let mood = json!({ "name": "Happy", "colour": "#F6C445", "emoji": "😊", "feel": "positive",
                       "order": 0, "old_id": "4" });
    pc.record("moods/mood", "REC-M", &mood);
    let log = json!({ "day": "2026-01-05", "moods": ["REC-M"], "order": 0, "old_id": "1" });
    pc.record("moods/log", "REC-L", &log);

    // Without the mark the move there was never finished, and the file is what counts.
    let work = tempfile::tempdir().unwrap();
    let kept = kept::read(&pc.old(), work.path()).unwrap();
    assert_eq!(kept.app("moods").there("log").count(), 3);

    pc.brings();
    pc.record("moods/carry", "REC-C", &json!({ "records": 2 }));
    let before = everything(&pc.old());
    let report = pc.brings();
    assert_eq!(
        count(&report, "moods"),
        (2, 0, 1, 1),
        "one is only in the file"
    );
    assert_eq!(count(&report, "days written down"), (3, 0, 1, 2));
    assert_eq!(pc.felt().len(), 3, "none of them came twice");
    assert!(
        before == everything(&pc.old()),
        "nothing of the old one changed"
    );

    let log = json!({ "day": "2026-01-09", "moods": ["REC-M"], "order": 1 });
    pc.record("moods/log", "REC-N", &log);
    assert_eq!(count(&pc.brings(), "days written down"), (4, 1, 1, 2));
}

fn everything(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    for one in fs::read_dir(folder).unwrap() {
        let path = one.unwrap().path();
        if path.is_dir() {
            all.extend(everything(&path));
        } else if !path.ends_with("records.db-shm") {
            all.insert(path.clone(), fs::read(path).unwrap());
        }
    }
    all
}

#[test]
fn a_file_that_cant_be_read_is_said_and_the_others_come() {
    let pc = Pc::new();
    pc.keeps("moods", &moods());
    pc.keeps("todo", &json!({}));
    let broken = pc.old().join("apps/todo/state.json");
    fs::write(
        broken,
        "{\"state\":{\"data\":{\"items\":[{\"text\":\"secret",
    )
    .unwrap();
    let report = pc.brings();
    assert!(report.unread.contains_key("todo") && report.came() == 5);
    assert!(!report.to_string().contains("secret"));
}

#[test]
fn what_is_here_already_isnt_written_over() {
    let pc = Pc::new();
    fs::create_dir_all(pc.notes().parent().unwrap()).unwrap();
    let mine = Mood {
        name: "happy".into(),
        colour: shared::Colour(0x11_1111),
        face: "x".into(),
        feel: Feel::Bad,
    };
    let mut things = Things::open(&pc.notes()).unwrap();
    things
        .change(SystemTime::now(), |turn| {
            let (lock, today) = (Lock::default(), TODAY);
            let write = Write {
                lock: &lock,
                today,
                coin: None,
                units: &Units::default(),
                made: Vec::new(),
            };
            write.brings(turn, &Piece::Mood(mine.clone()), &Set::default())
        })
        .unwrap();
    drop(things);
    pc.keeps("moods", &moods());
    let report = pc.brings();
    assert_eq!(count(&report, "moods"), (2, 1, 0, 1));
    assert_eq!(pc.sees(|book| book.all::<Mood>())[0].is, mine);
    assert!(report.is_copied);
    // It is as it was before any of it.
    let before = Things::open(&pc.beside(BEFORE)).unwrap();
    assert!(before.section_id(&["moods"]).unwrap().is_some());
    let kinds = before.section_id(&["moods", "kinds"]).unwrap().unwrap();
    assert_eq!(before.under(Some(kinds), false).unwrap().len(), 1);
}

#[test]
fn when_it_stopped_halfway_nothing_comes_twice_and_nothing_is_missed() {
    let pc = Pc::new();
    pc.keeps("moods", &moods());
    pc.brings();
    // The notes were saved, and the list wasn't yet.
    fs::rename(pc.beside(LEDGER), pc.beside(NEXT)).unwrap();
    assert_eq!((pc.brings().came(), pc.felt().len()), (0, 3));
    assert!(pc.beside(LEDGER).exists() && !pc.beside(NEXT).exists());

    // The list was there, and the notes weren't saved.
    fs::rename(pc.beside(LEDGER), pc.beside(NEXT)).unwrap();
    fs::remove_file(pc.notes()).unwrap();
    assert_eq!((pc.brings().came(), pc.felt().len()), (5, 3));

    // Nor when the list itself is broken: then nobody knows what is over.
    fs::write(pc.beside(LEDGER), "{").unwrap();
    assert!(bring(&pc.old(), &pc.notes(), &Here::default(), TODAY).is_err());
    assert_eq!(pc.felt().len(), 3);
}

#[test]
fn events_and_to_dos_come_with_all_that_was_said_of_them() {
    let pc = Pc::new();
    pc.keeps(
        "calendar",
        &json!({
            "events": [
                { "id": 1, "title": "Dentist", "date": "2026-07-01", "time": "09:30", "typeId": 2,
                  "repeat": "none", "remind": "1h", "guests": { "f1": "going" },
                  "guestNames": { "f1": "Sam" } },
                { "id": 2, "title": "Bins", "date": "2026-01-05", "typeId": 9, "repeat": "weekly",
                  "remind": "1d" },
                { "id": 3, "title": "", "date": "2026-01-05" },
                { "id": 4, "title": "Past", "date": "2026-01-05", "remind": "at" },
            ],
            "invites": [
                { "id": "i1", "title": "Party", "date": "2026-08-01", "repeat": "yearly",
                  "reply": "going", "host": "Kim", "color": "#112233", "gone": false },
                { "id": "i2", "title": "Off", "date": "2026-08-01", "gone": true },
            ],
        }),
    );
    pc.keeps(
        "todo",
        &json!({
            "lists": [{ "id": "l", "name": "Home", "color": "#112233" }],
            "items": [
                { "id": "a", "text": "Paint", "done": false, "listId": "l", "due": "2026-07-02",
                  "priority": 1, "doneAt": null },
                { "id": "b", "text": "Sweep", "done": true, "listId": null, "due": null,
                  "priority": 4, "doneAt": 1_780_000_000_000_i64 },
                { "id": "c", "text": "Lost", "done": true, "doneAt": null },
            ],
        }),
    );
    let report = pc.brings();
    assert_eq!(count(&report, "events"), (4, 3, 0, 1));
    assert_eq!(count(&report, "invites"), (2, 1, 0, 1));
    assert_eq!(count(&report, "to-dos"), (3, 2, 0, 1));

    let events = pc.sees(|book| book.all::<shared::parts::Event>());
    let dentist = &events[0].is;
    assert_eq!(
        dentist.colour,
        Some(shared::Colour(0xe0_795b)),
        "of its type"
    );
    let reminders = pc.sees(|book| book.all::<shared::parts::Reminder>());
    let when: Vec<_> = reminders
        .iter()
        .map(|one| (one.is.day, one.is.time.to_string(), one.is.every))
        .collect();
    let right = [
        (date(2026, 7, 1), "08:30:00".to_owned(), None),
        (date(2026, 1, 4), "09:00:00".to_owned(), Some(Every::Week)),
    ];
    assert_eq!(when, right);
    let id = events[0].id.parse().unwrap();
    let said = pc.sees(|book| Ok(book.things.look(id)?));
    let Some(Found::Piece(said)) = said.map(|found| found.is) else {
        panic!("it is a piece")
    };
    assert_eq!(Set::of(&said).all("with"), ["Sam (going)"]);
    assert_eq!(Set::of(&said).one("type"), Some("Work"));

    let todos = pc.sees(|book| book.all::<Todo>());
    let lists: Vec<_> = todos
        .iter()
        .map(|one| (one.is.list.as_deref(), one.is.by))
        .collect();
    assert_eq!(
        lists,
        [(Some("Home"), Some(date(2026, 7, 2))), (None, None)]
    );
    assert!(todos[0].is.done.is_none() && todos[1].is.done.is_some());
}

#[test]
fn habits_are_judged_as_they_were() {
    let pc = Pc::new();
    pc.keeps(
        "habits",
        &json!({
            "habits": [
                { "id": "read", "name": "Read", "icon": "book", "color": "#112233", "kind": "build",
                  "start": "2026-06-01", "log": { "2026-06-13": true, "2026-06-14": true },
                  "counts": {} },
                { "id": "smoke", "name": "Smoke", "color": "#112233", "kind": "cut",
                  "start": "2026-06-01", "log": {},
                  "taper": { "now": 6, "goal": 0, "every": 7, "unit": "cigarettes" },
                  "counts": { "2026-06-03": 9, "2026-06-11": 6, "2026-06-12": 7, "2026-06-13": 0 } },
            ],
            "taperEras": { "smoke": { "since": "2026-06-10", "past": [
                { "from": "2026-06-01", "until": "2026-06-10",
                  "taper": { "now": 10, "goal": 0, "every": 7, "unit": "cigarettes" } },
            ]}},
        }),
    );
    let report = pc.brings();
    assert_eq!(count(&report, "habits"), (2, 2, 0, 0));
    assert_eq!(count(&report, "habit days"), (6, 6, 0, 0));
    let days = date(2026, 6, 1)..=TODAY;
    let habits = pc.sees(|book| habits_of(book, &days)).habits;
    assert_eq!((habits[0].streak, habits[0].days.len()), (2, 2));
    let smoke = &habits[1];
    assert_eq!(smoke.habit.is.unit.as_deref(), Some("cigarettes"));
    let met: Vec<_> = smoke
        .days
        .iter()
        .map(|day| (day.day.day(), day.is_met))
        .collect();
    assert_eq!(met, [(3, true), (11, true), (12, false), (13, true)]);
}

#[test]
fn money_is_the_same_to_the_coin_and_moving_it_is_one_line() {
    let pc = Pc::new();
    pc.keeps(
        "money",
        &json!({
            "settings": { "currency": "EUR" },
            "accounts": [
                { "id": "a1", "name": "Bank", "kind": "checking", "opening": 10050, "order": 0 },
                { "id": "a2", "name": "Jar", "kind": "savings", "opening": -1, "order": 1 },
            ],
            "categories": [
                { "id": "c3", "name": "Food", "color": "#112233", "kind": "spend", "order": 0 },
                { "id": "c4", "name": "Fun", "color": "#112233", "kind": "spend", "order": 1 },
            ],
            "entries": [
                { "id": "e5", "accountId": "a1", "date": "2026-06-02", "amount": -1999,
                  "categoryId": "c3", "note": "Bread" },
                { "id": "e6", "accountId": "a2", "date": "2026-06-03", "amount": 500,
                  "categoryId": null, "note": "", "transfer": "t1" },
                { "id": "e7", "accountId": "a1", "date": "2026-06-03", "amount": -500,
                  "categoryId": null, "note": "", "transfer": "t1" },
                { "id": "e8", "accountId": "gone", "date": "2026-06-03", "amount": -1 },
            ],
            "budgets": { "c3": 20000 },
            "goals": [{ "id": "g1", "name": "Bike", "target": 50000, "color": "#112233",
                        "saved": [{ "date": "2026-05-01", "amount": 1000 }, { "date": "2026-05-02", "amount": 5 }] }],
            "bills": [
                { "id": "b1", "name": "Rent", "amount": -70000, "accountId": "a1",
                  "categoryId": null, "every": "month", "next": "2026-06-30", "anchor": 31 },
                { "id": "b2", "name": "Gym", "amount": -1, "every": "month", "next": "2026-07-01",
                  "paused": true },
            ],
        }),
    );
    let report = pc.brings();
    assert_eq!(count(&report, "payments"), (4, 3, 0, 1));
    assert_eq!(count(&report, "bills"), (2, 1, 0, 1));
    assert_eq!(
        count(&report, "money categories"),
        (1, 0, 0, 1),
        "only the unused one"
    );
    let days = date(2026, 6, 1)..=date(2026, 6, 30);
    let money = pc.sees(|book| money_of(book, &days));
    let now: Vec<i64> = money.accounts.iter().map(|one| one.now).collect();
    assert_eq!(now, [10050 - 1999 - 500, -1 + 500]);
    assert_eq!((money.paid.len(), money.unread), (2, 0));
    assert_eq!(money.budgets[0].spent, 1999);
    assert_eq!(money.goals[0].is.saved, 1005);
    // The 31st stays the 31st once it is paid.
    let bill = money.bills[0].id.clone();
    let mut things = Things::open(&pc.notes()).unwrap();
    let next = things.change(SystemTime::now(), |turn| {
        let (lock, today) = (Lock::default(), TODAY);
        let mut write = Write {
            lock: &lock,
            today,
            coin: None,
            units: &Units::default(),
            made: Vec::new(),
        };
        let day = date(2026, 6, 30);
        write.does(turn, &shared::parts::Write::PayBill { bill, day })?;
        let bills = write.book(turn).all_with::<shared::parts::Bill>(2)?.0;
        Ok::<_, Trouble>(bills[0].is.next)
    });
    assert_eq!(next.unwrap(), date(2026, 7, 31));
}

#[test]
fn food_and_workouts_come_whole() {
    let pc = Pc::new();
    pc.keeps(
        "food",
        &json!({
            "foods": [{ "id": "f1", "name": "Rice", "size": 100, "unit": "g", "kcal": 130,
                        "protein": 2.7, "carbs": 28, "fat": 0.3, "fav": true, "gone": false }],
            "entries": [
                { "id": "e1", "foodId": "f1", "day": "2026-06-01", "meal": "snacks", "qty": 1.5,
                  "at": "15:30" },
                { "id": "e2", "foodId": "f9", "day": "2026-06-01", "meal": "lunch", "qty": 1 },
            ],
            "targets": { "kcal": 2000, "mode": "percent", "chosen": true,
                         "split": { "protein": 25, "carbs": 45, "fat": 30 } },
        }),
    );
    let bench = json!({ "id": "x1", "name": "Bench", "sets": 3, "repMin": 8, "repMax": 12,
                        "rest": 90, "step": 2.5, "stepUnit": "kg" });
    pc.keeps(
        "workout",
        &json!({
            "program": {
                "days": ["r1", null, null, "r1", null, null, null],
                "routines": [
                    { "id": "r1", "name": "Push", "exercises": [bench] },
                    { "id": "r2", "name": "Any day", "exercises": [bench] },
                ],
            },
            "exercises": { "x2": { "id": "x2", "name": "Squat", "sets": 5, "repMin": 5, "repMax": 5 } },
            "history": [{ "id": "s1", "date": "2026-06-01", "routineId": "r1", "routineName": "Push",
                          "startedAt": 1_780_000_000_000_i64, "endedAt": 1_780_003_600_000_i64,
                          "unit": "kg", "exercises": [{ "id": "x1", "name": "Bench", "sets": [
                              { "weight": 62.5, "reps": 8 }, { "weight": 0, "reps": 12 },
                              { "weight": 70, "reps": 0 } ]}]}],
        }),
    );
    let report = pc.brings();
    assert_eq!(count(&report, "meals"), (2, 1, 0, 1));
    assert_eq!(count(&report, "workouts"), (1, 1, 0, 0));
    assert_eq!(count(&report, "sets"), (2, 2, 0, 0));
    assert_eq!(count(&report, "routines"), (2, 2, 0, 0));

    let eaten = pc
        .sees(|book| book.all_in::<shared::parts::Eaten>(&["food", "eaten"], 2))
        .0;
    let eaten = &eaten[0].is;
    assert_eq!((eaten.meal, eaten.amounts.calories), (Meal::Snack, 195.0));
    let goal = pc.sees(|book| book.all::<FoodGoal>()).remove(0).is.amounts;
    assert_eq!((goal.protein, goal.carbs, goal.fat), (125.0, 225.0, 67.0));

    let plan = pc.sees(|book| book.all::<shared::parts::Exercise>());
    let plan: Vec<_> = plan
        .iter()
        .map(|one| (one.is.routine.as_deref(), one.is.on, one.is.reps_to))
        .collect();
    let right = [
        (Some("Push"), Some(Weekday::Monday), Some(12)),
        (Some("Push"), Some(Weekday::Thursday), Some(12)),
        (Some("Any day"), None, Some(12)),
        (None, None, None),
    ];
    assert_eq!(plan, right);
    let lifted = pc
        .sees(|book| book.between::<shared::parts::Lifted>(book.ever(), 2))
        .0;
    let best = fitness::best(&lifted);
    assert_eq!(
        (lifted.len(), best[0].weight, lifted[1].is.weight),
        (2, Heavy::read("62.5 kg", Unit::Lb), None)
    );
    // Also once Bombers counts in pounds.
    let folder = tempfile::tempdir().unwrap();
    let mut units = Units::open(folder.path());
    units.becomes(Unit::Lb, std::time::UNIX_EPOCH);
    let things = Things::open(&pc.notes()).unwrap();
    let book = Book {
        things: &things,
        lock: &Lock::default(),
        today: TODAY,
        coin: None,
        units: &units,
    };
    let lifted = book
        .between::<shared::parts::Lifted>(book.ever(), 2)
        .unwrap();
    assert_eq!(fitness::best(&lifted.0)[0].weight, best[0].weight);
}

#[test]
fn notes_become_pages_in_the_same_folders() {
    let pc = Pc::new();
    let folder = pc.old().join("notebook/Trips");
    fs::create_dir_all(&folder).unwrap();
    let note =
        "---\r\nid: 01A\r\ntags: [far]\r\n---\r\n# Oslo\r\n\r\n- [ ] pack\r\nSee [[Money]]\r\n";
    fs::write(folder.join("Oslo.md"), note).unwrap();
    fs::write(folder.join("map.png"), [1, 2]).unwrap();
    fs::write(pc.old().join("notebook/Money.md"), "mine").unwrap();
    let report = pc.brings();
    assert_eq!(count(&report, "notes"), (2, 2, 0, 0));
    assert_eq!(count(&report, "other files among the notes"), (1, 0, 0, 1));
    let page = pc.sees(|book| {
        let id = book.things.section_id(&["Trips", "Oslo"])?.unwrap();
        Ok(book.things.under(Some(id), false)?)
    });
    let said: Vec<String> = page
        .iter()
        .filter_map(|one| match &one.is {
            Found::Piece(said) => Some(Set::of(said).line()),
            _ => None,
        })
        .collect();
    assert_eq!(said, ["tags far", "# Oslo", "- [ ] pack\nSee [[Money]]"]);
    let is_part = pc.sees(|book| Ok(book.things.section_id(&["money"])?.is_some()));
    assert!(!is_part, "a note called Money isn't the bank book");

    // It is known by its id, wherever it is now.
    fs::rename(folder.join("Oslo.md"), pc.old().join("notebook/Norway.md")).unwrap();
    assert_eq!(count(&pc.brings(), "notes"), (2, 0, 2, 0));
}

#[test]
fn people_are_at_the_top_with_what_was_said_of_them_already() {
    let mut pc = Pc::new();
    let anna = json!({ "name": "Anna", "old_id": "a-1", "birthday": "1990-02-03",
        "nickname": "Annie", "relationship": "r", "me": false, "page": "page.md",
        "avatar_file": "a.png", "created": "2025-03-04T05:06:07" });
    pc.record("bombers/person", "A", &anna);
    pc.record("bombers/person", "M", &json!({ "name": "Money" }));
    pc.record("bombers/relationship", "r", &json!({ "name": "Friend" }));
    let rows = [
        json!({ "person": "A", "kind": "tags", "label": "Favorites", "order": 0,
            "tags": ["tea", "snow"] }),
        json!({ "person": "A", "kind": "text", "label": "Work", "order": 1 }),
        json!({ "person": "A", "kind": "text", "label": "Family", "order": 2, "text": "a\nb" }),
    ];
    for (n, row) in rows.iter().enumerate() {
        pc.record("bombers/person-row", &format!("row {n}"), row);
    }
    pc.record(
        "bombers/tie",
        "t",
        &json!({ "a": "A", "b": "M", "label": "Friend" }),
    );
    pc.record("bombers/tie", "u", &json!({ "a": "A", "b": "gone" }));
    let folder = pc.old().join("people/a-1");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("page.md"), "Met at school\n\n- likes rain\n").unwrap();

    // The user has written about her in `tatl` before.
    fs::create_dir_all(pc.notes().parent().unwrap()).unwrap();
    let mut things = Things::open(&pc.notes()).unwrap();
    let wrote = things.change(SystemTime::now(), |turn| {
        let anna = turn.section(&["anna"])?;
        turn.add(last(Some(anna)), &Set::text("Met at school").said(), None)?;
        let about = Set::default().put("nickname", "Annie").said();
        turn.add(last(Some(anna)), &about, None)?;
        let likes = turn.section(&["anna", "favorites"])?;
        turn.add(last(Some(likes)), &Set::text("tea").said(), None)?;
        Ok::<_, termina_core::Error>(())
    });
    wrote.unwrap();
    drop(things);

    let report = pc.brings();
    assert_eq!(count(&report, "people"), (2, 2, 0, 0));
    assert_eq!(count(&report, "lists and lines about people"), (2, 2, 0, 0));
    assert_eq!(count(&report, "pages about people"), (1, 1, 0, 0));
    assert_eq!(count(&report, "pictures of people"), (1, 0, 0, 1));
    assert_eq!(count(&report, "ties between people"), (2, 1, 0, 1));
    let lines = |pc: &Pc, path: &[&str]| {
        pc.sees(|book| {
            let id = book.things.section_id(path)?.unwrap();
            let inside = book.things.under(Some(id), false)?.into_iter();
            let lines = inside.filter_map(|one| match &one.is {
                Found::Piece(said) => Some(Set::of(said).line()),
                _ => None,
            });
            Ok(lines.collect::<Vec<_>>())
        })
    };
    let right = [
        "Met at school",
        "nickname Annie",
        "birthday 1990-02-03  relationship Friend",
        "- likes rain",
        "Friend: [[Money]]",
    ];
    assert_eq!(lines(&pc, &["Anna"]), right);
    assert_eq!(lines(&pc, &["Notebook", "Money"]), ["Friend: [[anna]]"]);
    assert_eq!(lines(&pc, &["Anna", "Favorites"]), ["tea", "snow"]);
    assert_eq!(lines(&pc, &["Anna", "Family"]), ["a\nb"]);
    let has = |path: &[&str]| pc.sees(|book| Ok(book.things.section_id(path)?.is_some()));
    assert!(!has(&["Anna", "Work"]), "there was nothing in it");
    assert!(has(&["Notebook", "Money"]) && !has(&["Money"]));
    let linked = |path: &[&str]| {
        pc.sees(|book| {
            let id = book.things.section_id(path)?.unwrap();
            let mut sections = book.things.sections()?.into_iter();
            Ok(sections.find(|one| one.id == id).unwrap().linked.len())
        })
    };
    assert_eq!((linked(&["Anna"]), linked(&["Notebook", "Money"])), (1, 1));
    assert_eq!(count(&report, "names of ties between people"), (1, 1, 0, 0));

    let again = pc.brings();
    assert_eq!(count(&again, "people"), (2, 0, 2, 0));
    assert_eq!(count(&again, "names of ties between people"), (1, 0, 1, 0));
    assert_eq!(lines(&pc, &["Anna"]), right);
}

#[test]
fn what_has_no_place_yet_is_remembered_and_can_still_come() {
    let mut pc = Pc::new();
    let anna = json!({ "name": "Anna", "old_id": "a-1", "avatar_file": "a.png" });
    pc.record("bombers/person", "A", &anna);
    pc.brings();
    let ledger = |pc: &Pc| Ledger::read(&pc.beside(LEDGER)).unwrap().unwrap();
    let avatar = ["person-avatar_file/A", "person-avatar_file/a-1"].map(String::from);
    assert_eq!(ledger(&pc).waits, avatar.clone().into());

    // Also when it is all there is that is new.
    pc.record("bombers/photo", "P", &json!({ "person": "A" }));
    assert_eq!(pc.brings().came(), 0);
    let now = ledger(&pc);
    assert_eq!(now.waits.len(), 3);
    assert!(now.waits.contains("photo/P"));
    assert!(
        now.id(&["photo/P".into()]).is_none(),
        "it still counts as new"
    );
    assert_eq!(
        now.last.all["people"].came, 1,
        "of the last time anything came"
    );

    // As the Bombers that has a place for it leaves the list.
    let mut later = now;
    let came = avatar.map(|key| (key, "an id".into()));
    later.came.extend(came);
    later.write(&pc.beside(LEDGER)).unwrap();
    pc.brings();
    assert_eq!(ledger(&pc).waits, ["photo/P".to_owned()].into());
}

#[test]
fn a_drawing_becomes_a_page_that_is_drawn_on() {
    let pc = Pc::new();
    let ops = json!([
        { "k": "brush", "color": "#7990DE", "width": 59, "hardness": 0.5, "flow": 0.7, "a": 1,
          "s": 3, "pts": [1.5, 2, 1, 3, 4, 0.25] },
        { "k": "erase", "a": 1, "width": 36, "hardness": 1, "flow": 1, "s": 3, "pts": [1, 2, 1] },
    ]);
    let layers =
        json!([{ "id": "l", "visible": true, "opacity": 1, "blend": "normal", "ops": ops }]);
    let page = json!({ "id": "first", "name": "", "w": 1280, "h": 800, "layers": layers });
    let empty = json!({ "id": "p2", "name": "", "w": 1280, "h": 800, "layers": [] });
    pc.keeps(
        "scratch-pad",
        &json!({ "pages": [page, empty], "strokes": [] }),
    );
    // There is a note that is called that already.
    fs::create_dir_all(pc.old().join("notebook")).unwrap();
    fs::write(pc.old().join("notebook/Scratch pad.md"), "mine").unwrap();
    let report = pc.brings();
    assert_eq!(count(&report, "drawings"), (2, 1, 0, 1));
    assert_eq!(count(&report, "notes"), (1, 1, 0, 0));
    let strokes = pc.sees(|book| {
        let id = book.things.section_id(&["Scratch pad 2"])?.unwrap();
        Ok(crate::notes::pages::page(book, &id.to_string())?
            .unwrap()
            .strokes)
    });
    assert_eq!(strokes.len(), 2);
    assert_eq!(strokes[0].is.points, [1.5, 2.0, 1.0, 3.0, 4.0, 0.25]);
    let (soft, flow) = (0.0, 1.0);
    assert_eq!(strokes[1].is.pen, shared::parts::Pen::Eraser { soft, flow });
    assert_eq!(count(&pc.brings(), "drawings"), (2, 0, 1, 1));
}

#[test]
fn what_was_chosen_there_comes_unless_it_was_chosen_here() {
    use crate::settings::{self, Settings};
    use shared::Value as Choice;

    let pc = Pc::new();
    pc.keeps(
        "pomodoro",
        &json!({ "focusMin": 50, "shortMin": 7, "longMin": 900 }),
    );
    let place = |id: &str, name: &str| {
        json!({ "id": id, "name": name, "admin": "Bavaria", "country": "Germany",
                "lat": 48.1, "lon": 11.6 })
    };
    let weather = json!({ "active": "b", "places": [place("a", "Ulm"), place("b", "Munich")],
                          "units": { "temp": "f", "wind": "mph", "clock": "12" } });
    pc.keeps("weather", &weather);
    let mut mine = Settings::open(pc.folder.path()).unwrap();
    let focus = settings::find(settings::FOCUS).unwrap();
    mine.choose(focus, &Choice::Number(30.0));
    mine.save().unwrap();
    let (report, chosen) = pc.brings_all();
    let town = chosen.town.unwrap();
    assert_eq!(
        (town.name.as_str(), town.within.as_str()),
        ("Munich", "Bavaria, Germany")
    );
    let right = [
        (settings::BREAK, Choice::Number(7.0)),
        (settings::DEGREES, Choice::Word("fahrenheit".into())),
        (settings::DISTANCE, Choice::Word("miles".into())),
        (settings::HOURS, Choice::Word("12".into())),
    ];
    assert_eq!(chosen.settings, right);
    assert_eq!(count(&report, "timer lengths"), (3, 1, 0, 2));
    assert_eq!(count(&report, "weather places"), (2, 1, 0, 1));
    assert_eq!(count(&pc.brings(), "weather units"), (3, 0, 3, 0));
}

#[test]
fn every_game_finds_what_it_saved_and_one_that_comes_later_too() {
    let pc = Pc::new();
    pc.saves("pinball/records.json", r#"{"high":4200}"#);
    pc.saves("pinball/saved.json", r#"{"best":4200,"game":{"ball":2}}"#);
    pc.saves("rustworks/progress.json", r#"{"chapter":3}"#);
    pc.saves("engine-gba/files/a.state", "\u{1}\0 no text");
    pc.saves("workbench/saved.json", "{}");
    pc.saves("no game!/saved.json", "{}");
    fs::create_dir_all(pc.old().join("games/empty")).unwrap();
    let before = everything(&pc.old());
    let mut report = pc.brings();
    assert_eq!(count(&report, games::GAMES), (2, 0, 0, 2));
    assert_eq!(told(&report), None);
    // `chess` never saved anything, and the others aren't names of games.
    pc.has(&["chess", "pinball", "..", ""], &mut report);
    assert_eq!(count(&report, games::GAMES), (2, 1, 0, 1));
    assert_eq!(count(&report, "saves of a console's games"), (1, 0, 0, 1));
    assert!(told(&report).unwrap().contains("matches (1)"));
    assert!(before == everything(&pc.old()));
    let right = json!({ "records": { "high": 4200 },
                        "saved": { "best": 4200, "game": { "ball": 2 } } });
    assert_eq!(pc.saved("pinball"), right);
    // It isn't here yet, and what it saved is.
    assert_eq!(
        pc.saved("rustworks"),
        json!({ "progress": { "chapter": 3 } })
    );
    let state = pc.beside(games::COPIES).join("engine-gba/files/a.state");
    assert_eq!(fs::read(state).unwrap(), b"\x01\0 no text");
    for none in [
        "workbench",
        "empty",
        "chess",
        "",
        "..",
        "../../old/games/pinball",
    ] {
        assert_eq!(pc.saved(none), json!({}), "{none}");
    }

    let ledger = || Ledger::read(&pc.beside(LEDGER)).unwrap().unwrap();
    let waits = ["game/engine-gba", "game/rustworks"].map(String::from);
    assert_eq!(ledger().waits, waits.into());
    assert!(ledger().came.contains_key("game/pinball"));
    let mut again = Report::default();
    pc.has(&["pinball"], &mut again);
    assert_eq!(again, Report::default());

    // The old one is played on, and then it is gone.
    pc.saves("pinball/saved.json", r#"{"best":9000}"#);
    pc.saves("chess/saved.json", r#"{"best":7}"#);
    let mut report = pc.brings();
    pc.has(&["chess", "pinball"], &mut report);
    assert_eq!(count(&report, games::GAMES), (3, 1, 1, 1));
    fs::remove_dir_all(pc.old().join("games")).unwrap();
    assert_eq!(pc.brings().came(), 0);
    assert_eq!(pc.saved("pinball")["saved"], json!({ "best": 9000 }));
    assert_eq!(pc.saved("chess"), json!({ "saved": { "best": 7 } }));

    // The last one comes when the old Bombers is no longer there.
    let mut report = Report::default();
    pc.has(&["rustworks"], &mut report);
    assert_eq!(count(&report, games::GAMES), (1, 1, 0, 0));
    assert_eq!(
        told(&report).unwrap(),
        "Came over from the old Bombers: games' scores and matches (1)"
    );
}

/// Those of version 21 that open from Bombers' own folder: the first six, and what comes with them.
const FIRST: [&str; 6] = [
    "candy-stack",
    "dead-mans-shell",
    "demons-hand",
    "pinball",
    "riichi",
    "solitaire",
];
const THEN: [&str; 12] = [
    "battleship",
    "bomb-party",
    "chess",
    "connect-four",
    "dodge-trainer",
    "mahjong-match",
    "mancala",
    "minesweeper",
    "monopoly",
    "songless",
    "stackfall",
    "word-sprint",
];

#[test]
fn all_the_games_of_the_desk_get_their_own_in_two_goes() {
    let pc = Pc::new();
    let saved = json!({ "best": 9_007_199_254_740_991_u64, "level": 0.1, "name": "Zoë 🎲",
                        "game": { "board": [[0, 1], [null, -3]], "over": false } });
    let table = json!({ "seats": ["you", null], "bank": 20580 });
    for game in FIRST.iter().chain(&THEN) {
        let mut own = saved.clone();
        own["of"] = json!(game);
        pc.saves(&format!("{game}/saved.json"), &own.to_string());
        pc.saves(&format!("{game}/room-match.json"), &table.to_string());
    }
    let mut report = pc.brings();
    pc.has(&FIRST, &mut report);
    assert_eq!(count(&report, games::GAMES), (18, 6, 0, 12));
    let mut report = pc.brings();
    pc.has(&[&FIRST[..], &THEN[..]].concat(), &mut report);
    assert_eq!(count(&report, games::GAMES), (18, 12, 6, 0));
    assert!(told(&report).unwrap().ends_with("matches (12)"));
    for game in FIRST.iter().chain(&THEN) {
        let mut own = saved.clone();
        own["of"] = json!(game);
        assert_eq!(
            pc.saved(game),
            json!({ "saved": own, "room-match": table }),
            "{game}"
        );
    }
}

#[test]
fn the_notes_are_still_copied_first_when_only_games_came_before() {
    let pc = Pc::new();
    pc.saves("pinball/saved.json", r#"{"best":1}"#);
    pc.has(&["pinball"], &mut pc.brings());
    assert!(!pc.notes().exists());
    drop(Things::open(&pc.notes()).unwrap());
    pc.keeps("moods", &moods());
    assert!(pc.brings().is_copied);
    assert!(pc.beside(BEFORE).exists());
}

#[test]
fn a_save_that_isnt_whole_never_takes_the_place_of_one_that_is() {
    let pc = Pc::new();
    pc.saves("chess/saved.json", r#"{"best":7}"#);
    pc.has(&["chess"], &mut pc.brings());
    pc.saves("chess/saved.json", r#"{"best":"#);
    pc.saves("chess/other.json", "[1]");
    pc.saves("mancala/saved.json", "\0\0\0");
    let report = pc.brings();
    let unread: Vec<&String> = report.unread.keys().collect();
    assert_eq!(unread, ["the game chess", "the game mancala"]);
    assert_eq!(count(&report, games::GAMES), (1, 0, 1, 0));
    assert_eq!(
        pc.saved("chess"),
        json!({ "other": [1], "saved": { "best": 7 } })
    );
    assert_eq!(pc.saved("mancala"), json!({}));

    pc.saves("mancala/saved.json", r#"{"best":3}"#);
    let mut report = pc.brings();
    pc.has(&["chess", "mancala"], &mut report);
    assert_eq!(count(&report, games::GAMES), (2, 1, 1, 0));
    assert_eq!(pc.saved("mancala")["saved"]["best"], 3);
}

#[test]
fn no_old_bombers_leaves_no_trace() {
    let pc = Pc::new();
    assert_eq!(pc.brings(), Report::default());
    assert!(!pc.notes().exists() && !pc.beside(LEDGER).exists());
}

/// The user's own, as a copy, and only looked at by its counts:
/// `OLD=<the copied folder> NEW=<an empty folder> cargo test -- --ignored the_copy --nocapture`
#[test]
#[ignore = "needs a copy of an old Bombers"]
fn the_copy_comes_over_whole_and_once() {
    let folder = |name| PathBuf::from(std::env::var_os(name).unwrap());
    let (old, notes) = (folder("OLD"), folder("NEW").join("termina.db"));
    assert!(!notes.exists() && old != notes);
    let before = everything(&old);
    let today = jiff::Zoned::now().date();
    let mut first = bring(&old, &notes, &Here::default(), today).unwrap();
    let games: BTreeSet<String> = FIRST.iter().chain(&THEN).map(|id| (*id).into()).collect();
    are_here(&notes, &games, &mut first.0).unwrap();
    println!("{}\n{}", first.0, told(&first.0).unwrap_or_default());
    for game in &games {
        let found = saves(notes.parent().unwrap(), game);
        println!(
            "{game}: {}",
            found.keys().cloned().collect::<Vec<_>>().join(", ")
        );
        let there = fs::read_dir(old.join("games").join(game))
            .unwrap()
            .flatten();
        let mut many = 0;
        for file in there.map(|one| one.path()) {
            let name = file.file_stem().unwrap().to_str().unwrap();
            let is: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            assert!(found[name] == is, "{game} has {name} as it was");
            many += 1;
        }
        assert_eq!(found.len(), many, "{game} has all of it");
    }
    let again = bring(&old, &notes, &Here::default(), today).unwrap().0;
    println!("again:\n{again}");
    assert_eq!(again.came(), 0);
    assert!(before == everything(&old), "nothing of the old one changed");
}
