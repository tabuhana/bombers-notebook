//! What the games of the old Bombers had saved. All of it is copied here as it is, also of a game
//! that comes later, so nothing is lost when the old Bombers goes. A game asks for its own when it
//! opens and has saved nothing here yet. What its files mean only the game knows.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde_json::Value;

use super::parts::{Is, Over};

/// Beside the notes, with a folder for each game.
pub const COPIES: &str = "from-old-bombers.games";
/// How it is counted, a game at a time.
pub const GAMES: &str = "games' scores and matches";
const CARTRIDGES: &str = "saves of a console's games";

/// Until a window says that it has the game.
pub const NOT_HERE: &str = "the game isn't here yet, and they come with it";
/// These played the games of a console, which has no place on the desk yet.
const CONSOLES: [&str; 2] = ["emulator", "engine-gba"];
/// What Fuse was tried with.
const NO_GAME: &str = "workbench";

/// Copies what is new or changed there. `unread` gets what can't be read, and why.
pub fn all(
    old: &Path,
    beside: &Path,
    is_over: impl Fn(&str) -> bool,
    over: &mut Over,
    unread: &mut BTreeMap<String, String>,
) {
    let folder = match fs::read_dir(old) {
        Ok(folder) => folder,
        Err(why) if why.kind() == io::ErrorKind::NotFound => return,
        Err(why) => {
            unread.insert("games".into(), why.to_string());
            return;
        }
    };
    let mut games: Vec<String> = folder
        .flatten()
        .filter(|one| one.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|one| one.file_name().into_string().ok())
        .filter(|id| is_an_id(id) && id != NO_GAME)
        .collect();
    games.sort();
    for id in games {
        let copy = beside.join(COPIES).join(&id);
        let mut trouble = None;
        copy_all(&old.join(&id), &copy, &mut trouble);
        if let Some(why) = trouble {
            unread.insert(format!("the game {id}"), why);
        }
        if !copy.is_dir() {
            continue;
        }
        let keys = vec![key(&id)];
        if CONSOLES.contains(&id.as_str()) {
            over.waits(keys, CARTRIDGES, "their console isn't here yet");
        } else if is_over(&keys[0]) {
            over.puts(keys, GAMES, Is::Elsewhere);
        } else {
            over.waits(keys, GAMES, NOT_HERE);
        }
    }
}

/// What a game goes by in the list of what is over.
pub fn key(id: &str) -> String {
    format!("game/{id}")
}

pub fn is_copied(beside: &Path, id: &str) -> bool {
    is_an_id(id) && beside.join(COPIES).join(id).is_dir()
}

/// Every file of one game that has saved something, by its name without the ending.
pub fn saves(beside: &Path, game: &str) -> BTreeMap<String, Value> {
    if !is_an_id(game) {
        return BTreeMap::new();
    }
    let folder = fs::read_dir(beside.join(COPIES).join(game));
    let files = folder.into_iter().flatten().flatten();
    files
        .map(|one| one.path())
        .filter(|path| is_json(path))
        .filter_map(|path| {
            let name = path.file_stem()?.to_str()?.to_owned();
            Some((name, serde_json::from_slice(&fs::read(&path).ok()?).ok()?))
        })
        .collect()
}

/// As the old Bombers allows them, so none leads to another folder.
fn is_an_id(name: &str) -> bool {
    let fits = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_');
    !name.is_empty() && name.chars().all(fits)
}

fn is_json(path: &Path) -> bool {
    path.extension().is_some_and(|ending| ending == "json")
}

/// A file that fails doesn't stop the others. The first trouble is kept.
fn copy_all(from: &Path, to: &Path, trouble: &mut Option<String>) {
    let mut fails = |why: String| {
        trouble.get_or_insert(why);
    };
    let folder = match fs::read_dir(from) {
        Ok(folder) => folder,
        Err(why) => return fails(why.to_string()),
    };
    let mut folders = Vec::new();
    for one in folder.flatten() {
        let (path, to) = (one.path(), to.join(one.file_name()));
        // A link is neither, and is left alone.
        match one.file_type() {
            Ok(kind) if kind.is_dir() => folders.push((path, to)),
            Ok(kind) if kind.is_file() => {
                if let Err(why) = copy(&path, &to) {
                    fails(why);
                }
            }
            Ok(_) => {}
            Err(why) => fails(why.to_string()),
        }
    }
    for (from, to) in folders {
        copy_all(&from, &to, trouble);
    }
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    let say = |why: io::Error| why.to_string();
    let bytes = fs::read(from).map_err(say)?;
    // It may be half written just now. What was copied before is better than that.
    if is_json(from) && serde_json::from_slice::<serde::de::IgnoredAny>(&bytes).is_err() {
        return Err("a file of it isn't whole".into());
    }
    if fs::read(to).is_ok_and(|there| there == bytes) {
        return Ok(());
    }
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(say)?;
    }
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    fs::write(&part, &bytes).map_err(say)?;
    fs::rename(&part, to).map_err(say)
}
