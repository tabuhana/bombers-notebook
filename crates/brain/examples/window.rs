//! A window that isn't real, for the tests: it says what it hears in files.

use std::sync::mpsc::channel;
use std::time::Duration;

use shared::{Heard, Home, Look, Talk, Tell};

fn main() {
    let home = Home::find().unwrap();
    let folder = home.folder.clone();
    let note = |name: &str| std::fs::write(folder.join(name), "").unwrap();
    if folder.join("stops").exists() {
        // Whoever opened it has left by then, so nothing else happens at that moment.
        std::thread::sleep(Duration::from_secs(1));
        return;
    }
    let mut look = Look::default();
    look.can.insert("close-window".into(), Vec::new());
    look.games.insert("pinball".into());
    let (say, heard) = channel();
    let hears = move |heard| drop(say.send(heard));
    let _talk = Talk::open(home, &shared::program(), Some(look), hears).unwrap();
    for heard in heard {
        match heard {
            Heard::Tell(Tell::State(_)) => note("opened"),
            Heard::Tell(Tell::Show) => note("in front"),
            Heard::Tell(Tell::Notice(notice)) => {
                std::fs::write(folder.join("card"), notice.text).unwrap();
            }
            Heard::Tell(Tell::Quit) | Heard::Lost(_) => break,
            Heard::Tell(_) => {}
        }
    }
}
