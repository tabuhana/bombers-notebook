//! A brain that isn't real, and what a window does when it goes.

use std::path::Path;
use std::sync::mpsc::channel;
use std::time::Duration;

use bombers_shared::{Ask, Chosen, Heard, Home, Lock, Mixer, State, Talk, Tell, accept, open};

/// Whoever is still talking hears `Quit` first, and doesn't start it again.
#[test]
fn quit_is_heard_even_by_someone_who_was_still_talking() {
    for _ in 0..30 {
        let folder = tempfile::tempdir().unwrap();
        let home = Home::new(folder.path().into()).unwrap();
        let mut runtime = tokio::runtime::Builder::new_current_thread();
        let runtime = runtime.enable_all().build().unwrap();
        let door = runtime.block_on(async { open(&home).unwrap() });
        let (say, heard) = channel();
        let hears = move |it| drop(say.send(it));
        let nothing = Path::new("no-such-program");
        let talk = Talk::open(home.clone(), nothing, None, hears).unwrap();
        for n in 0..5 {
            talk.say(Ask::Show { n });
        }
        runtime.block_on(async {
            let mut line = accept(&door).await.unwrap();
            let _: Option<Ask> = line.hears.next().await.unwrap();
            let state = State {
                list: Vec::new(),
                chosen: Chosen::default(),
                themes: Vec::new(),
                mixer: Mixer::default(),
                lock: Lock::default(),
            };
            line.tells.say(&Tell::State(state)).await.unwrap();
            line.tells.say(&Tell::Quit).await.unwrap();
        });
        // Only now has it really hung up.
        drop((door, runtime));
        let mut is_told = false;
        while let Ok(it) = heard.recv_timeout(Duration::from_secs(5)) {
            match it {
                Heard::Tell(tell) => is_told |= matches!(tell, Tell::Quit),
                Heard::Lost(why) => panic!("it would start the brain again: {why}"),
            }
        }
        assert!(is_told);
    }
}
