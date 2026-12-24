//! The keys of the person's AIs, in Windows' own password store.

use anyhow::{Context, Result};
use keyring::{Entry, Error};
use serde::{Deserialize, Serialize};
use shared::{Home, Secret};

pub struct Locked {
    folder: String,
}

/// A key is kept with the one address it is for, so it never goes to another.
#[derive(Serialize, Deserialize)]
struct Kept {
    address: String,
    key: Option<Secret>,
}

impl Locked {
    /// Each folder has its own, so a test never meets the user's.
    pub fn new(home: &Home) -> Self {
        Self {
            folder: home.folder.to_string_lossy().into_owned(),
        }
    }

    pub fn keep(&self, ai: &str, address: &str, key: Option<Secret>) -> Result<()> {
        let address = address.to_owned();
        let kept = serde_json::to_string(&Kept { address, key })?;
        let done = self.entry(ai)?.set_password(&kept);
        done.context("The key couldn't be put in Windows' password store")
    }

    /// None when it has to be connected again.
    pub fn key(&self, ai: &str, address: &str) -> Result<Option<Option<Secret>>> {
        let kept = match self.entry(ai)?.get_password() {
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
        match self.entry(ai)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(why) => Err(why).context("The key couldn't be taken out of Windows' store"),
        }
    }

    fn entry(&self, ai: &str) -> Result<Entry> {
        let entry = Entry::new(&format!("Bombers AI {ai}"), &self.folder);
        entry.context("Windows' password store can't be used")
    }
}
