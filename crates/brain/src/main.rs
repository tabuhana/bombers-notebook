// No terminal comes along with it.
#![windows_subsystem = "windows"]

use std::process::ExitCode;

use bombers_brain::{STARTUP, desktop, open, stay};
use shared::{Home, STAY};

fn main() -> ExitCode {
    let asked = std::env::args().nth(1);
    let done = Home::find().and_then(|home| match asked.as_deref() {
        Some(STAY) => Ok(stay::stay(&home)),
        Some(STARTUP) => open::with_windows(&home),
        _ => open::window(&home),
    });
    done.unwrap_or_else(|why| {
        // Nothing of Bombers is on the screen that could say it.
        desktop::notice(&format!("{why:#}"));
        ExitCode::FAILURE
    })
}
