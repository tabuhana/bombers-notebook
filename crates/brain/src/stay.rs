//! The brain while it is on. Whoever needs it starts it, and it leaves by itself once
//! nobody has talked to it for a while.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::Result;
use notify::{RecursiveMode, Watcher};
use shared::{BEGAN, Home, Line};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

use crate::room::{News, Room};

const ALONE: Duration = Duration::from_secs(10);
const LAST_WORDS: Duration = Duration::from_secs(1);

pub async fn stay(home: &Home) -> ExitCode {
    match on(home).await {
        Ok(()) => ExitCode::SUCCESS,
        // Whoever started it is still reading, if it never got as far as being on.
        Err(why) => {
            let _ = tell(&format!("{why:#}"));
            ExitCode::FAILURE
        }
    }
}

fn tell(line: &str) -> Result<()> {
    let mut out = std::io::stdout();
    writeln!(out, "{line}")?;
    Ok(out.flush()?)
}

async fn on(home: &Home) -> Result<()> {
    let Some(claim) = home.claim()? else {
        return tell(BEGAN);
    };
    let door = shared::open(home)?;
    let mut room = Room::open(home)?;
    tell(BEGAN)?;

    let (say, mut news) = unbounded_channel();
    // It stops watching when this is dropped.
    let _watch = watch(room.themes_folder(), say.clone());
    let mut talks = JoinSet::new();
    let mut next = 0;
    while !room.is_off() {
        tokio::select! {
            came = shared::accept(&door) => {
                next += 1;
                talks.spawn(talk(next, came?, say.clone()));
            }
            Some(heard) = news.recv() => {
                room.hear(heard);
                while let Ok(heard) = news.try_recv() {
                    room.hear(heard);
                }
                room.settle();
            }
            Some(_) = talks.join_next() => {}
            () = sleep(ALONE), if room.is_empty() => break,
        }
    }
    // Hanging up is what ends each talk, after its last words.
    drop(room);
    drop(door);
    let _ = timeout(LAST_WORDS, async {
        while talks.join_next().await.is_some() {}
    })
    .await;
    drop(claim);
    Ok(())
}

// Without it a new theme still shows the next time Bombers is started.
fn watch(folder: &Path, say: UnboundedSender<News>) -> Option<impl Watcher + use<>> {
    std::fs::create_dir_all(folder).ok()?;
    let heard = move |_| drop(say.send(News::Themes));
    let mut watch = notify::recommended_watcher(heard).ok()?;
    watch.watch(folder, RecursiveMode::Recursive).ok()?;
    Some(watch)
}

async fn talk(id: u64, line: Line, say: UnboundedSender<News>) {
    let Line {
        mut hears,
        mut tells,
    } = line;
    let (tell, mut told) = unbounded_channel();
    if say.send(News::Came(id, tell)).is_err() {
        return;
    }
    let listen = async {
        while let Ok(Some(ask)) = hears.next().await {
            if say.send(News::Said(id, ask)).is_err() {
                return;
            }
        }
    };
    let speak = async {
        while let Some(tell) = told.recv().await {
            if tells.say(&tell).await.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = listen => {}
        () = speak => {}
    }
    let _ = say.send(News::Left(id));
}
