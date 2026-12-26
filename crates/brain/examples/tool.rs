//! Stands in for one of Bombers' own programs in the tests: it says each line it is given,
//! and prints what it hears.

use std::io::BufRead;
use std::path::PathBuf;

use shared::{Heard, Home, Talk};

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    if ["list", "open"].contains(&words[0].as_str()) {
        return is_link(&words);
    }
    let program = PathBuf::from(&words[0]);
    // What it can do itself, for one that is the window.
    let look = words.get(1).map(|look| serde_json::from_str(look).unwrap());
    let hear = |heard| match heard {
        Heard::Tell(tell) => println!("{}", serde_json::to_string(&tell).unwrap()),
        Heard::Lost(why) => eprintln!("{why}"),
    };
    let talk = Talk::open(Home::find().unwrap(), &program, look, hear).unwrap();
    for line in std::io::stdin().lock().lines() {
        talk.say(serde_json::from_str(&line.unwrap()).unwrap());
    }
}

/// As Link's own program, with the apps out of `apps.json` in its folder.
fn is_link(words: &[String]) {
    let folder = PathBuf::from(std::env::var_os("LINK_HOME").unwrap());
    match words[1].as_str() {
        "--json" => match std::fs::read_to_string(folder.join("apps.json")) {
            Ok(apps) => println!("{apps}"),
            Err(_) => println!(r#"{{"apps":[]}}"#),
        },
        "a-broken" => {
            println!(r#"{{"now":"starting"}}"#);
            eprintln!("It needs something this PC doesn't have");
            std::process::exit(1);
        }
        id => {
            println!(r#"{{"now":"starting"}}"#);
            std::fs::write(folder.join("opened"), id).unwrap();
            println!(r#"{{"now":"open"}}"#);
        }
    }
}
