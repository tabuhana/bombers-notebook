//! What is in Windows' own password store: the keys of the person's AIs, and the lock.

use anyhow::{Context, Result};
use keyring::{Entry, Error};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use shared::{Home, Secret};

const LOCK: &str = "Bombers lock";

pub struct Store {
    folder: String,
}

/// A key is kept with the one address it is for, so it never goes to another.
#[derive(Serialize, Deserialize)]
struct Kept {
    address: String,
    key: Option<Secret>,
}

impl Store {
    /// Each folder has its own, so a test never meets the user's.
    pub fn new(home: &Home) -> Self {
        Self {
            folder: home.folder.to_string_lossy().into_owned(),
        }
    }

    pub fn keep(&self, ai: &str, address: &str, key: Option<Secret>) -> Result<()> {
        let address = address.to_owned();
        let kept = serde_json::to_string(&Kept { address, key })?;
        let done = self.key_entry(ai)?.set_password(&kept);
        done.context("The key couldn't be put in Windows' password store")
    }

    /// None when it has to be connected again.
    pub fn key(&self, ai: &str, address: &str) -> Result<Option<Option<Secret>>> {
        let kept = match self.key_entry(ai)?.get_password() {
            Ok(kept) => kept,
            Err(Error::NoEntry) => return Ok(None),
            Err(why) => return Err(why).context("Windows' password store can't be read"),
        };
        // What serde would say of it could have the key in it.
        let kept = serde_json::from_str::<Kept>(&kept).ok();
        let kept = kept.filter(|kept| kept.address == address);
        Ok(kept.map(|kept| kept.key))
    }

    pub fn forget(&self, ai: &str) -> Result<()> {
        let gone = gone(self.key_entry(ai)?.delete_credential());
        gone.context("The key couldn't be taken out of Windows' store")
    }

    pub fn keep_lock(&self, lock: &impl Serialize) -> Result<()> {
        // As bytes twice as much fits.
        let done = self.entry(LOCK)?.set_secret(&serde_json::to_vec(lock)?);
        done.context("The lock couldn't be put in Windows' password store")
    }

    /// One that can't be read is an error: without it, what is locked would be open.
    pub fn lock<T: DeserializeOwned>(&self) -> Result<Option<T>> {
        let kept = match self.entry(LOCK)?.get_secret() {
            Ok(kept) => kept,
            Err(Error::NoEntry) => return Ok(None),
            Err(why) => return Err(why).context("Windows' password store can't be read"),
        };
        let kept = serde_json::from_slice(&kept).ok();
        let kept = kept.context("The lock in Windows' password store can't be read");
        kept.map(Some)
    }

    pub fn forget_lock(&self) -> Result<()> {
        let gone = gone(self.entry(LOCK)?.delete_credential());
        gone.context("The lock couldn't be taken out of Windows' store")
    }

    fn key_entry(&self, ai: &str) -> Result<Entry> {
        self.entry(&format!("Bombers AI {ai}"))
    }

    fn entry(&self, name: &str) -> Result<Entry> {
        let entry = Entry::new(name, &self.folder);
        entry.context("Windows' password store can't be used")
    }
}

fn gone(done: keyring::Result<()>) -> keyring::Result<()> {
    match done {
        Err(Error::NoEntry) => Ok(()),
        done => done,
    }
}
