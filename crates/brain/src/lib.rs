//! Bombers itself: what it can do, keys, settings and themes, and staying on in the
//! background. It has no look.

mod ai;
mod answers;
mod apps;
mod asker;
mod bell;
mod cards;
mod clock;
mod confirm;
pub mod desktop;
mod keys;
mod library;
mod list;
mod lock;
mod mixer;
mod monitor;
mod moon;
mod music;
mod network;
mod notes;
pub mod open;
mod outlines;
mod pin;
mod play_key;
mod played;
mod region;
mod room;
mod settings;
mod showing;
mod speakers;
mod startup;
pub mod stay;
pub mod store;
mod themes;
mod weather;
mod weather_map;

/// What Windows starts it with.
pub const STARTUP: &str = "startup";
