//! Starting with Windows. Nothing here is written before the user turns it on.

use anyhow::Result;
use shared::Home;
use windows_registry::CURRENT_USER;

use crate::STARTUP;

const WINDOWS: &str = r"Software\Microsoft\Windows\CurrentVersion";
const NAME: &str = "Bombers";

pub struct Startup {
    run: String,
    /// Where Windows keeps what was turned off in its own settings.
    allowed: String,
    line: String,
}

impl Startup {
    /// Only for the user's own Bombers. A test, or a second one, never gets to Windows.
    pub fn of(home: &Home) -> Result<Option<Self>> {
        if !home.is_the_usual() {
            return Ok(None);
        }
        Self::under(WINDOWS).map(Some)
    }

    fn under(key: &str) -> Result<Self> {
        let program = std::env::current_exe()?;
        Ok(Self {
            run: format!(r"{key}\Run"),
            allowed: format!(r"{key}\Explorer\StartupApproved\Run"),
            line: format!("\"{}\" {STARTUP}", program.display()),
        })
    }

    pub fn turn_on(&self) -> Result<()> {
        CURRENT_USER
            .create(&self.run)?
            .set_string(NAME, &self.line)?;
        remove(&self.allowed);
        Ok(())
    }

    pub fn turn_off(&self) -> Result<()> {
        remove(&self.run);
        remove(&self.allowed);
        // Windows says the same when it wasn't there and when it couldn't.
        let is_there = CURRENT_USER
            .open(&self.run)
            .is_ok_and(|run| run.get_string(NAME).is_ok());
        anyhow::ensure!(
            !is_there,
            "Windows keeps starting Bombers. Turn it off in Task Manager"
        );
        Ok(())
    }

    /// The user can turn it off in Windows too, and that counts.
    pub fn is_off_in_windows(&self) -> bool {
        let Ok(allowed) = CURRENT_USER.open(&self.allowed) else {
            return false;
        };
        let said = allowed.get_value(NAME).ok();
        said.and_then(|said| said.first().copied())
            .is_some_and(|first| first % 2 == 1)
    }
}

fn remove(key: &str) {
    if let Ok(key) = CURRENT_USER.create(key) {
        let _ = key.remove_value(NAME);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_registry::Type;

    // A place of its own, where Windows never looks.
    struct Place(String);

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = CURRENT_USER.remove_tree(&self.0);
        }
    }

    #[test]
    fn it_goes_on_and_off_and_windows_can_say_no() {
        let place = Place(format!(r"Software\Bombers test {}", std::process::id()));
        let startup = Startup::under(&place.0).unwrap();
        let line = || {
            let run = CURRENT_USER.open(&startup.run).unwrap();
            run.get_string(NAME).ok()
        };
        startup.turn_on().unwrap();
        assert_eq!(line().unwrap(), startup.line);
        assert!(!startup.is_off_in_windows());

        let allowed = CURRENT_USER.create(&startup.allowed).unwrap();
        allowed.set_bytes(NAME, Type::Bytes, &[3, 0, 0, 0]).unwrap();
        assert!(startup.is_off_in_windows());
        startup.turn_on().unwrap();
        assert!(!startup.is_off_in_windows());

        startup.turn_off().unwrap();
        assert_eq!(line(), None);
    }

    #[test]
    fn a_folder_of_a_test_never_gets_to_windows() {
        let folder = tempfile::tempdir().unwrap();
        let home = Home::new(folder.path().into()).unwrap();
        assert!(Startup::of(&home).unwrap().is_none());
    }
}
