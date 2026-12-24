//! Bombers itself: what it can do, keys, settings and themes, and staying on in the
//! background. It has no look.

pub mod desktop;
mod keys;
mod list;
mod mixer;
pub mod open;
mod play_key;
mod room;
mod settings;
mod speakers;
mod startup;
pub mod stay;
mod themes;

/// What Windows starts it with.
pub const STARTUP: &str = "startup";
