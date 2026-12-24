//! Which of Bombers' own programs is talking. Windows says so, not the program.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

use crate::settings::{AI_AGENT, AI_LINK};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    /// Where the user is, and the Agent pane.
    Window,
    Link,
}

const PROGRAMS: &[(&str, Asker)] = &[
    ("happy-mask.exe", Asker::Window),
    ("bombers-link.exe", Asker::Link),
];

impl Asker {
    /// Only what lies beside this program is Bombers' own.
    pub fn of(process: u32) -> Option<Self> {
        let program = program(process)?;
        let this = std::env::current_exe().ok()?;
        if folder(&program)? != folder(&this)? {
            return None;
        }
        let name = program.file_name()?.to_str()?;
        let mut programs = PROGRAMS.iter();
        let known = programs.find(|(known, _)| name.eq_ignore_ascii_case(known));
        known.map(|(_, asker)| *asker)
    }

    /// The setting that lets it use the AI.
    pub fn switch(self) -> &'static str {
        match self {
            Self::Window => AI_AGENT,
            Self::Link => AI_LINK,
        }
    }
}

fn folder(program: &Path) -> Option<PathBuf> {
    program.parent()?.canonicalize().ok()
}

fn program(process: u32) -> Option<PathBuf> {
    let mut name = [0_u16; 1024];
    let mut length = name.len() as u32;
    // SAFETY: what is opened is closed here, and `length` is how much fits in `name`.
    let is_read = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if process.is_null() {
            return None;
        }
        let is_read = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut length);
        CloseHandle(process);
        is_read != 0
    };
    is_read.then(|| String::from_utf16_lossy(&name[..length as usize]).into())
}
