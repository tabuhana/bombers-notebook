//! What happens when the user opens Bombers, or Windows does.

use std::process::{Child, Command, ExitCode, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use shared::{Ask, FOLDER, Home, Tell, connect, take_over};
use tokio::time::timeout;

use crate::{desktop, settings};

const WAIT: Duration = Duration::from_secs(10);
/// It lies beside this program.
const LOOK: &str = "happy-mask.exe";

pub fn window(home: &Home) -> Result<ExitCode> {
    ask(home, false)
}

/// It only waits by the clock, unless the user has that off.
pub fn with_windows(home: &Home) -> Result<ExitCode> {
    ask(home, true)
}

fn ask(home: &Home, is_with_windows: bool) -> Result<ExitCode> {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    let runtime = runtime.enable_all().build()?;
    runtime.block_on(async {
        // The brain is this same program.
        let program = std::env::current_exe()?;
        // Only the user makes another version leave, by opening this one.
        let (mut line, state) = if is_with_windows {
            connect(home, &program, None).await?
        } else {
            take_over(home, &program).await?
        };
        let waits = state.chosen.word(settings::BACKGROUND) == Some(settings::ON);
        if is_with_windows && waits {
            return Ok(ExitCode::SUCCESS);
        }
        desktop::let_others_in_front();
        line.tells.say(&Ask::Show { n: 1 }).await?;
        let done = async {
            loop {
                match line.hears.next().await? {
                    Some(Tell::Done { trouble, .. }) => return anyhow::Ok(trouble),
                    Some(_) => {}
                    None => bail!("Bombers stopped before its window was open"),
                }
            }
        };
        let done = timeout(WAIT, done);
        match done.await.context("Bombers doesn't answer")?? {
            None => Ok(ExitCode::SUCCESS),
            Some(trouble) => bail!(trouble),
        }
    })
}

/// Starts the look.
pub fn look(home: &Home) -> Result<Child> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let program = std::env::current_exe()?.with_file_name(LOOK);
    let mut look = Command::new(&program);
    look.env(FOLDER, &home.folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    let missing = || format!("Bombers can't open its window: {}", program.display());
    look.spawn().with_context(missing)
}
