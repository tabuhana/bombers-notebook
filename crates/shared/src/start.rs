//! Reaching the brain, and starting it when it isn't on.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde::de::IgnoredAny;
use tokio::time::{sleep, timeout};

use crate::{Ask, Do, FOLDER, Home, Line, Look, SPEAKS, State, Tell, VERSION};

/// What a brain prints once it can be talked to.
pub const BEGAN: &str = "on";
/// What makes the program be the brain.
pub const STAY: &str = "stay";
const TRIES: u32 = 40;
const BETWEEN: Duration = Duration::from_millis(50);
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);
/// It waits for its window, which gets five seconds.
const LEAVES_WITHIN: Duration = Duration::from_secs(10);
/// How every version up to 16 refuses another. They don't know `opens`, but can be asked to quit.
const UP_TO_16: &str = "This and Bombers aren't the same version. Close both and start again";
const STUCK: &str = "Bombers is running, but doesn't answer. Right-click its icon by the clock, \
                     choose Quit Bombers, and open it again";
const STAYS: &str = "An older Bombers is still running. Right-click its icon by the clock, \
                     choose Quit Bombers, and open this one again";

/// Bombers itself, which lies beside this program.
pub fn program() -> PathBuf {
    let name = "bombers.exe";
    let this = std::env::current_exe();
    this.map_or_else(|_| name.into(), |this| this.with_file_name(name))
}

enum Greeted {
    By(Line, Box<State>),
    /// By one on its way out, that hung up instead of answering.
    Nobody,
    /// It is older, and makes room.
    Older(Line),
}

pub async fn connect(home: &Home, program: &Path, look: Option<&Look>) -> Result<(Line, State)> {
    let look = look.cloned();
    reach(home, program, look, None).await
}

/// For opening Bombers. An older one that is still on goes first, the way it does when the
/// user quits it.
pub async fn take_over(home: &Home, program: &Path) -> Result<(Line, State)> {
    reach(home, program, None, Some(VERSION)).await
}

async fn reach(
    home: &Home,
    program: &Path,
    look: Option<Look>,
    opens: Option<u32>,
) -> Result<(Line, State)> {
    let hello = Ask::Hello {
        speaks: SPEAKS,
        look,
        opens,
    };
    for _ in 0..TRIES {
        match Line::to(home).await {
            Ok(line) => match greet(line, &hello, opens.is_some()).await? {
                Greeted::By(line, state) => return Ok((line, *state)),
                Greeted::Nobody => {}
                Greeted::Older(line) => gone(home, line).await?,
            },
            Err(_) => start(home, program)?,
        }
        sleep(BETWEEN).await;
    }
    bail!("Bombers is on, but doesn't answer")
}

async fn greet(mut line: Line, hello: &Ask, is_opening: bool) -> Result<Greeted> {
    if line.tells.say(hello).await.is_err() {
        return Ok(Greeted::Nobody);
    }
    let answer = timeout(ANSWERS_WITHIN, line.hears.next()).await;
    match answer.map_err(|_| anyhow!(STUCK))? {
        Ok(Some(Tell::State(state))) => Ok(Greeted::By(line, Box::new(state))),
        Ok(Some(Tell::Quit)) if is_opening => Ok(Greeted::Older(line)),
        Ok(Some(Tell::Refused(why))) if is_opening && why == UP_TO_16 => {
            let what = Do::new("quit");
            // When it can't be told, it is going already.
            let _ = line.tells.say(&Ask::Do { n: 1, what }).await;
            Ok(Greeted::Older(line))
        }
        Ok(Some(Tell::Refused(why))) => bail!(why),
        Ok(Some(_)) => bail!("Bombers answered with something else"),
        Err(error) if error.is::<serde_json::Error>() => Err(error),
        // Windows calls hanging up an error too.
        Ok(None) | Err(_) => Ok(Greeted::Nobody),
    }
}

/// Once it has hung up and let go of the folder.
async fn gone(home: &Home, mut line: Line) -> Result<()> {
    let gone = async {
        while let Ok(Some(_)) = line.hears.next::<IgnoredAny>().await {}
        while home.claim()?.is_none() {
            sleep(BETWEEN).await;
        }
        Ok(())
    };
    let gone = timeout(LEAVES_WITHIN, gone).await;
    gone.map_err(|_| anyhow!(STAYS))?
}

fn start(home: &Home, program: &Path) -> Result<()> {
    inherit_nothing();
    let mut command = Command::new(program);
    command
        .arg(STAY)
        .env(FOLDER, &home.folder)
        .current_dir(&home.folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    apart(&mut command);
    let missing = || format!("Bombers couldn't start: {}", program.display());
    let mut brain = command.spawn().with_context(missing)?;
    let mut began = String::new();
    let told = brain.stdout.take().with_context(missing)?;
    BufReader::new(told).read_line(&mut began)?;
    match began.trim() {
        BEGAN => Ok(()),
        "" => bail!("Bombers stopped before it was on"),
        why => bail!("Bombers couldn't start: {why}"),
    }
}

// So closing what started it doesn't take it along.
fn apart(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x8;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

// The brain would hold on to where this prints, and a program waiting for the end of
// that would wait for as long as the brain is on.
#[allow(unsafe_code)]
fn inherit_nothing() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};

    for ours in [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ] {
        // SAFETY: it only changes a flag, and says no to a handle that isn't one.
        unsafe { SetHandleInformation(ours, HANDLE_FLAG_INHERIT, 0) };
    }
}
