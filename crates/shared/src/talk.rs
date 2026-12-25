//! A line that stays open, on a thread of its own.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Result, bail};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::sleep;

use crate::{Ask, Home, Look, Tell, connect};

const AGAIN: Duration = Duration::from_secs(1);

#[derive(Debug)]
#[expect(clippy::large_enum_variant, reason = "there is one at a time")]
pub enum Heard {
    /// The first one is the whole `State`, and so is the first after `Lost`.
    Tell(Tell),
    /// The brain stopped, and why. It is started again by itself, but not after `Quit`.
    Lost(String),
}

/// The line closes when this is dropped.
pub struct Talk(UnboundedSender<Ask>);

struct Side {
    home: Home,
    program: PathBuf,
    look: Option<Look>,
    said: UnboundedReceiver<Ask>,
}

impl Talk {
    pub fn open(
        home: Home,
        program: &Path,
        look: Option<Look>,
        heard: impl FnMut(Heard) + Send + 'static,
    ) -> Result<Self> {
        let (say, said) = unbounded_channel();
        let side = Side {
            home,
            program: program.into(),
            look,
            said,
        };
        let mut runtime = tokio::runtime::Builder::new_current_thread();
        let runtime = runtime.enable_all().build()?;
        let thread = std::thread::Builder::new().name("bombers".into());
        thread.spawn(move || runtime.block_on(side.keep(heard)))?;
        Ok(Self(say))
    }

    pub fn say(&self, ask: Ask) {
        // It only fails when the thread is gone, which is when `heard` broke.
        let _ = self.0.send(ask);
    }
}

impl Side {
    async fn keep(mut self, mut heard: impl FnMut(Heard)) {
        while let Err(why) = self.hold(&mut heard).await {
            if self.said.is_closed() {
                return;
            }
            heard(Heard::Lost(format!("{why:#}")));
            sleep(AGAIN).await;
            if self.said.is_closed() {
                return;
            }
        }
    }

    async fn hold(&mut self, heard: &mut impl FnMut(Heard)) -> Result<()> {
        let (mut line, state) = connect(&self.home, &self.program, self.look.as_ref()).await?;
        heard(Heard::Tell(Tell::State(state)));
        let (mut is_quitting, mut listens) = (false, true);
        loop {
            tokio::select! {
                // Windows calls hanging up an error too.
                tell = line.hears.next() => match tell.or_else(|why| if is_quitting { Ok(None) } else { Err(why) })? {
                    Some(tell) => {
                        is_quitting |= matches!(tell, Tell::Quit);
                        heard(Heard::Tell(tell));
                    }
                    None if is_quitting => return Ok(()),
                    None => bail!("Bombers stopped"),
                },
                ask = self.said.recv(), if listens => match ask {
                    // It has hung up, but what it said last can be `Quit`, and still has to be read.
                    Some(ask) => listens = line.tells.say(&ask).await.is_ok(),
                    None => return Ok(()),
                },
            }
        }
    }
}
