//! A folder for a test, that takes along what was started in it.

use std::path::Path;

use sysinfo::{Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tempfile::TempDir;

pub struct Folder(TempDir);

impl Folder {
    pub fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // One that went well has seen everything leave by itself, and says so if it doesn't.
        if std::thread::panicking() {
            end(self.path());
        }
    }
}

/// The brain works in its folder, whichever program it is.
fn end(folder: &Path) {
    let what = ProcessRefreshKind::nothing()
        .with_cwd(UpdateKind::Always)
        .with_exe(UpdateKind::Always);
    let Ok(mut system) = System::new() else {
        return;
    };
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    let is_in = |one: &&Process| {
        let mut places = [one.cwd(), one.exe()].into_iter().flatten();
        places.any(|place| place.starts_with(folder))
    };
    for one in system.processes().values().filter(is_in) {
        let _ = one.kill_and_wait();
    }
}
