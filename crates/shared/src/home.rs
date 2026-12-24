//! The folder Bombers keeps its things in.

use std::fs::{File, TryLockError};
use std::path::PathBuf;

use anyhow::{Context, Result};
use interprocess::local_socket::{GenericNamespaced, Name, ToNsName};

pub const FOLDER: &str = "BOMBERS_HOME";

#[derive(Debug, Clone)]
pub struct Home {
    pub folder: PathBuf,
}

fn usual() -> Option<PathBuf> {
    Some(std::env::home_dir()?.join(".config").join("bombers"))
}

impl Home {
    pub fn find() -> Result<Self> {
        let folder = match std::env::var_os(FOLDER) {
            Some(folder) => PathBuf::from(folder),
            None => usual().context("this computer has no home folder")?,
        };
        Self::new(folder)
    }

    /// The user's own, and not one made for a test.
    pub fn is_the_usual(&self) -> bool {
        usual().is_some_and(|usual| usual == self.folder)
    }

    pub fn new(folder: PathBuf) -> Result<Self> {
        let folder = std::path::absolute(folder)?;
        std::fs::create_dir_all(&folder)
            .with_context(|| format!("could not make {}", folder.display()))?;
        Ok(Self { folder })
    }

    /// Held by the one brain that is on. None when another has it.
    pub fn claim(&self) -> Result<Option<File>> {
        let file = File::create(self.folder.join("bombers.lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    // Each folder has a brain of its own, so a test never talks to the real one.
    pub(crate) fn door(&self) -> Result<Name<'static>> {
        let folder = self.folder.to_string_lossy().to_lowercase();
        // FNV-1a: the same in every program, whichever Rust built it.
        let start = 0xcbf2_9ce4_8422_2325_u64;
        let mark = folder.bytes().fold(start, |mark, byte| {
            (mark ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        Ok(format!("bombers-{mark:016x}").to_ns_name::<GenericNamespaced>()?)
    }
}
