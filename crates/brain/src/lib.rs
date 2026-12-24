//! Bombers itself: what it can do, keys, settings and themes, and staying on in the
//! background. It has no look.

pub mod desktop;
mod keys;
mod list;
pub mod open;
mod room;
mod settings;
mod startup;
pub mod stay;
mod themes;

/// What Windows starts it with.
pub const STARTUP: &str = "startup";
