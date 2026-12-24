//! What the person's AI is being asked, and by whom. The key never leaves the brain.

use std::collections::BTreeMap;

use shared::{Home, NewAi, Question, Secret, Tell};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::AbortHandle;

use crate::ai::{self, Ai};
use crate::asker::Asker;
use crate::locked::Locked;
use crate::room::News;
use crate::settings;

pub struct Answers {
    say: UnboundedSender<News>,
    locked: Locked,
    /// By who asked, and their number for it.
    running: BTreeMap<(u64, u64), Running>,
    /// Stopped halfway, and not told yet.
    pub stopped: Vec<(u64, u64)>,
}

struct Running {
    task: AbortHandle,
    asker: Asker,
    ai: String,
}

/// An AI that answered when it was being connected.
pub struct Found {
    pub ai: settings::Ai,
    pub key: Option<Secret>,
}

impl Answers {
    pub fn new(home: &Home, say: UnboundedSender<News>) -> Self {
        Self {
            say,
            locked: Locked::new(home),
            running: BTreeMap::new(),
            stopped: Vec::new(),
        }
    }

    /// Whether it is there, before anything is kept. It is told by `News::Found`.
    pub fn look_at(&self, id: u64, n: u64, new: NewAi) -> Result<(), String> {
        if new.name.trim().is_empty() {
            return Err("It needs a name".into());
        }
        let address = ai::address(&new.address)?;
        let key = new.key.filter(|key| !key.reveal().is_empty());
        let say = self.say.clone();
        tokio::spawn(async move {
            let there = Ai::new(address.clone(), key.clone());
            let found = there.models().await.map(|models| {
                let ai = settings::Ai::new(&new.name, address, models);
                Box::new(Found { ai, key })
            });
            let _ = say.send(News::Found(id, n, found));
        });
        Ok(())
    }

    pub fn keep(&self, ai: &settings::Ai, key: Option<Secret>) -> Result<(), String> {
        let kept = self.locked.keep(&ai.id, &ai.address, key);
        kept.map_err(|why| why.to_string())
    }

    pub fn forget(&self, ai: &str) -> Result<(), String> {
        self.locked.forget(ai).map_err(|why| why.to_string())
    }

    pub fn ask(
        &mut self,
        (id, n): (u64, u64),
        asker: Asker,
        ai: &settings::Ai,
        model: String,
        question: Question,
        tell: UnboundedSender<Tell>,
    ) -> Result<(), String> {
        if self.running.contains_key(&(id, n)) {
            return Err("That number is still being answered".into());
        }
        let key = self.locked.key(&ai.id, &ai.address);
        let key = key.map_err(|why| why.to_string())?;
        let key = key.ok_or_else(|| format!("{} has to be connected again", ai.name))?;
        let there = Ai::new(ai.address.clone(), key);
        let say = self.say.clone();
        let task = tokio::spawn(async move {
            let words = |words| drop(tell.send(Tell::Words { n, words }));
            let trouble = there.answer(&model, &question, words).await.err();
            let _ = say.send(News::Answered(id, n, trouble));
        });
        let running = Running {
            task: task.abort_handle(),
            asker,
            ai: ai.id.clone(),
        };
        self.running.insert((id, n), running);
        Ok(())
    }

    /// False when it was stopped just before.
    pub fn has_ended(&mut self, id: u64, n: u64) -> bool {
        self.running.remove(&(id, n)).is_some()
    }

    /// By who asked, their number, which program they are, and which AI it is.
    pub fn stop(&mut self, which: impl Fn(u64, u64, Asker, &str) -> bool) {
        let which = |(id, n): &(u64, u64), it: &mut Running| which(*id, *n, it.asker, &it.ai);
        for (asked, running) in self.running.extract_if(.., which) {
            running.task.abort();
            self.stopped.push(asked);
        }
    }
}
