//! What is typed.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use shared::{Ask, By, Do, Home, Key, Line, State, Tell, Wrong, connect, find};
use tokio::time::timeout;

use crate::show;

/// The words that aren't things on the list.
pub const OWN: &[&str] = &["find", "key", "off", "stay", "help"];
const WAIT: Duration = Duration::from_secs(10);
const CLOSEST: usize = 5;

const HELP: &str = "\
bomb                          everything Bombers can do
bomb find <words>             look for something
bomb <thing> [which]          do it: bomb theme nord
bomb theme nord for weather   only for one app; same for weather puts it back
bomb key <thing> [which]      which key does it
bomb key <thing> alt-x        give it a key, or none
bomb off                      stop Bombers when nothing is open
bomb -h, bomb -v
";

struct Talk {
    line: Line,
    state: State,
}

pub async fn run(home: &Home, typed: &[String]) -> Result<String> {
    let first = typed.first().map(String::as_str);
    match first {
        Some("-h" | "--help" | "help") => return Ok(HELP.into()),
        Some("-v" | "--version") => return Ok(format!("bomb {}\n", env!("CARGO_PKG_VERSION"))),
        _ => {}
    }
    // The brain is this same program.
    let program: PathBuf = std::env::current_exe()?;
    let (line, state) = connect(home, &program, None).await?;
    for trouble in &state.chosen.troubles {
        eprintln!("{trouble}");
    }
    let mut talk = Talk { line, state };
    let rest = typed.get(1..).unwrap_or_default().join(" ");
    match first {
        None => Ok(show::all(&talk.state.list, &talk.state.chosen)),
        Some("find") => talk.find(&rest),
        Some("key") => talk.key(&rest).await,
        Some("off") => {
            talk.ask(Ask::Off { n: 1 }).await?;
            Ok(String::new())
        }
        Some(_) => talk.does(&typed.join(" ")).await,
    }
}

impl Talk {
    fn find(&self, words: &str) -> Result<String> {
        let found = find(&self.state.list, words);
        if found.is_empty() {
            bail!("Nothing found for {words}");
        }
        Ok(show::found(&found, &self.state.chosen))
    }

    async fn does(&mut self, line: &str) -> Result<String> {
        let what = Do::read(line).context("Do what?")?;
        let what = what.named(&self.state.list);
        let (list, chosen) = (&self.state.list, &self.state.chosen);
        match what.check(list) {
            Err(Wrong::Unfinished(_)) => {
                let thing = list.iter().find(|thing| thing.id == what.id);
                return Ok(thing.map_or_else(String::new, |thing| show::one(thing, chosen)));
            }
            Err(Wrong::Unknown(why)) => bail!("{why}{}", self.closest(line)),
            // A theme can have been put in the folder just now, so the brain has the last word.
            Ok(_) | Err(Wrong::NoChoice(_)) => {}
            Err(why @ Wrong::Other(_)) => bail!("{why}"),
        }
        let said = Ask::Do {
            n: 1,
            what: what.clone(),
        };
        let is_known = what.check(list).is_ok();
        if let Err(why) = self.ask(said).await {
            let closest = if is_known {
                String::new()
            } else {
                self.closest(line)
            };
            bail!("{why}{closest}");
        }
        let thing = self.state.list.iter().find(|thing| thing.id == what.id);
        let thing = thing.filter(|thing| thing.by == By::Bombers);
        Ok(thing.map_or_else(String::new, |thing| show::changed(thing, &what)))
    }

    fn closest(&self, line: &str) -> String {
        let mut found = find(&self.state.list, line);
        found.truncate(CLOSEST);
        if found.is_empty() {
            return String::new();
        }
        let shown = show::found(&found, &self.state.chosen);
        format!(". The closest:\n{}", shown.trim_end())
    }

    async fn key(&mut self, line: &str) -> Result<String> {
        let what = Do::read(line).context("The key for what? bomb key home")?;
        let list = &self.state.list;
        let what = what.named(list);
        let is_whole = |what: &Do| {
            let checked = what.check(list);
            matches!(checked, Ok(_) | Err(Wrong::Unfinished(_)))
        };
        if is_whole(&what) {
            let key = self.state.chosen.key_of(&what);
            let shown = key.map_or("none".into(), Key::shown);
            return Ok(format!("{what}: {shown}\n"));
        }
        let (thing, key) = line.rsplit_once(' ').unwrap_or((line, ""));
        let what = Do::read(thing).map(|what| what.named(list));
        let what = what.filter(is_whole);
        let Some(what) = what else {
            bail!("There is no {line}{}", self.closest(line));
        };
        let key: Option<Key> = match key {
            "none" => None,
            key => Some(key.parse().map_err(anyhow::Error::msg)?),
        };
        let shown = key.as_ref().map_or("none".into(), Key::shown);
        let said = format!("{what}: {shown}\n");
        self.ask(Ask::Key { n: 1, what, key }).await?;
        Ok(said)
    }

    /// Each command asks one thing, and waits for it to be done.
    async fn ask(&mut self, ask: Ask) -> Result<()> {
        self.line.tells.say(&ask).await?;
        let trouble = timeout(WAIT, async {
            loop {
                match self.line.hears.next().await? {
                    Some(Tell::Done { trouble, .. }) => return anyhow::Ok(trouble),
                    Some(_) => {}
                    None => bail!("Bombers stopped before it was done"),
                }
            }
        });
        match trouble.await.context("Bombers doesn't answer")?? {
            None => Ok(()),
            Some(trouble) => bail!(trouble),
        }
    }
}
