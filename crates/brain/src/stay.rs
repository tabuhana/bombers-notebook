//! The brain while it is on. Whoever needs it starts it, and with the background off it
//! leaves by itself once nobody has talked to it for a while.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::Result;
use jiff::Timestamp;
use notify::{RecursiveMode, Watcher};
use shared::{BEGAN, Home, Line, Listener};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use crate::asker::Asker;
use crate::desktop::{Desktop, desktop};
use crate::room::{News, Room};
use crate::{region, speakers};

const ALONE: Duration = Duration::from_secs(10);
const LAST_WORDS: Duration = Duration::from_secs(1);
/// A PC that slept, or a clock that was set, is noticed by then.
const RINGS_WITHIN: Duration = Duration::from_secs(20);
/// For a window to close.
const QUITS_WITHIN: Duration = Duration::from_secs(5);

/// Windows wants the icon on the thread the program began with, so the brain has its own.
pub fn stay(home: &Home) -> ExitCode {
    let (say, news) = unbounded_channel();
    let (desktop, here) = desktop(say.clone());
    let home = home.clone();
    let brain = std::thread::spawn(move || {
        let mut runtime = tokio::runtime::Builder::new_current_thread();
        let on = async { on(&home, say, news, &desktop).await };
        let done = runtime.enable_all().build().map_err(Into::into);
        let done = done.and_then(|runtime| runtime.block_on(on));
        // Whoever started it is still reading, if it never got as far as being on.
        if let Err(why) = &done {
            let _ = tell(&format!("{why:#}"));
        }
        desktop.end();
        done.is_ok()
    });
    here.stay();
    match brain.join() {
        Ok(true) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

fn tell(line: &str) -> Result<()> {
    let mut out = std::io::stdout();
    writeln!(out, "{line}")?;
    Ok(out.flush()?)
}

async fn on(
    home: &Home,
    say: UnboundedSender<News>,
    mut news: UnboundedReceiver<News>,
    desktop: &Desktop,
) -> Result<()> {
    let Some(claim) = home.claim()? else {
        return tell(BEGAN);
    };
    let door = door(home).await?;
    let mut room = Room::open(home, say.clone())?;
    tell(BEGAN)?;

    // Both stop watching when they are dropped.
    let _watch = watch(room.themes_folder(), say.clone());
    // Without it new speakers show the next time Bombers is started.
    let _speakers = speakers::watch(say.clone());
    region::watch(home, say.clone());
    let mut talks = JoinSet::new();
    let mut next = 0;
    let (mut alone, mut quits) = (None, None);
    while !room.is_off() {
        desktop.icon(room.has_icon());
        desktop.playing(room.playing());
        if let Some(words) = room.notice() {
            desktop.notice(words);
        }
        for notice in room.rang() {
            desktop.ring(notice);
        }
        let rings = room.rings_at().map(|at| {
            let left = at.duration_since(Timestamp::now()).unsigned_abs();
            let is_over = at <= Timestamp::now();
            if is_over {
                Duration::ZERO
            } else {
                left.min(RINGS_WITHIN)
            }
        });
        let alone = until(&mut alone, !room.is_needed(), ALONE);
        let quits = until(&mut quits, room.is_quitting(), QUITS_WITHIN);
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
            // Then nobody may need it any more.
            () = room.window_stops() => {}
            () = sleep(rings.unwrap_or_default()), if rings.is_some() => room.settle(),
            () = sleep_until(quits.unwrap_or_else(Instant::now)), if quits.is_some() => break,
            () = sleep_until(alone.unwrap_or_else(Instant::now)), if alone.is_some() => break,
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

/// The one before lets go of the folder a moment before Windows has closed its line.
async fn door(home: &Home) -> Result<Listener> {
    let last = Instant::now() + LAST_WORDS;
    loop {
        match shared::open(home) {
            Err(_) if Instant::now() < last => sleep(Duration::from_millis(20)).await,
            door => return door,
        }
    }
}

/// When it has been so for that long, counted from when it began. Other news doesn't start it again.
fn until(end: &mut Option<Instant>, is_so: bool, long: Duration) -> Option<Instant> {
    *end = is_so.then(|| end.unwrap_or_else(|| Instant::now() + long));
    *end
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
        process,
        mut hears,
        mut tells,
    } = line;
    let (tell, mut told) = unbounded_channel();
    if say
        .send(News::Came(id, tell, process.and_then(Asker::of)))
        .is_err()
    {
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
