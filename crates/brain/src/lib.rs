//! Bombers itself: what it can do, keys, settings and themes, and staying on in the
//! background. It has no look.

mod ai;
mod answers;
mod asker;
mod confirm;
pub mod desktop;
mod keys;
mod list;
mod lock;
mod mixer;
pub mod open;
mod pin;
mod play_key;
mod room;
mod settings;
mod speakers;
mod startup;
pub mod stay;
pub mod store;
mod themes;

/// What Windows starts it with.
pub const STARTUP: &str = "startup";
