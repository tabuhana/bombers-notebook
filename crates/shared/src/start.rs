//! Reaching the brain, and starting it when it isn't on.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::time::sleep;

use crate::{Ask, FOLDER, Home, Line, Look, SPEAKS, State, Tell};

/// What a brain prints once it can be talked to.
pub const BEGAN: &str = "on";
const TRIES: u32 = 40;
const BETWEEN: Duration = Duration::from_millis(50);

/// The brain's program: beside this one, or wherever the terminal finds it.
pub fn program() -> PathBuf {
    let name = format!("bomb{}", std::env::consts::EXE_SUFFIX);
    let this = std::env::current_exe().ok();
    let beside = this.map(|this| this.with_file_name(&name));
    let beside = beside.filter(|beside| beside.is_file());
    beside.unwrap_or_else(|| name.into())
}

pub async fn connect(home: &Home, program: &Path, look: Option<&Look>) -> Result<(Line, State)> {
    for _ in 0..TRIES {
        match Line::to(home).await {
            // It can be on its way out, and hang up instead of answering.
            Ok(line) => {
                if let Some(greeted) = greet(line, look).await? {
                    return Ok(greeted);
                }
            }
            Err(_) => start(home, program)?,
        }
        sleep(BETWEEN).await;
    }
    bail!("Bombers is on, but doesn't answer")
}

async fn greet(mut line: Line, look: Option<&Look>) -> Result<Option<(Line, State)>> {
    let look = look.cloned();
    let speaks = SPEAKS;
    if line.tells.say(&Ask::Hello { speaks, look }).await.is_err() {
        return Ok(None);
    }
    match line.hears.next().await {
        Ok(Some(Tell::State(state))) => Ok(Some((line, state))),
        Ok(Some(Tell::Refused(why))) => bail!(why),
        Ok(Some(_)) => bail!("Bombers answered with something else"),
        Err(error) if error.is::<serde_json::Error>() => Err(error),
        // Windows calls hanging up an error too.
        Ok(None) | Err(_) => Ok(None),
    }
}

fn start(home: &Home, program: &Path) -> Result<()> {
    inherit_nothing();
    let mut command = Command::new(program);
    command
        .arg("stay")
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

// So closing the terminal doesn't take it along.
#[cfg(windows)]
fn apart(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x8;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

#[cfg(unix)]
fn apart(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

// The brain would hold on to where this prints, and a program waiting for the end of
// that would wait for as long as the brain is on.
#[cfg(windows)]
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

#[cfg(unix)]
fn inherit_nothing() {}
