//! Stands in for one of Bombers' own programs in the tests: it says each line it is given,
//! and prints what it hears.

use std::io::BufRead;
use std::path::PathBuf;

use shared::{Heard, Home, Talk};

fn main() {
    let program = PathBuf::from(std::env::args().nth(1).unwrap());
    let hear = |heard| match heard {
        Heard::Tell(tell) => println!("{}", serde_json::to_string(&tell).unwrap()),
        Heard::Lost(why) => eprintln!("{why}"),
    };
    let talk = Talk::open(Home::find().unwrap(), &program, None, hear).unwrap();
    for line in std::io::stdin().lock().lines() {
        talk.say(serde_json::from_str(&line.unwrap()).unwrap());
    }
}
