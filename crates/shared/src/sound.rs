//! What can be heard, and how loud it should be. Whoever plays something sets its own level:
//! Windows keeps one for every web view on the PC, so it can't be done from outside.

use serde::{Deserialize, Serialize};

/// Something that can be heard, said by whoever plays it, for as long as it is open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    /// Its level is remembered by this.
    pub id: String,
    pub name: String,
    pub kind: SoundKind,
    /// What it is from, among what can be locked.
    #[serde(default)]
    pub section: Option<String>,
    pub is_playing: bool,
    /// Music stops for it.
    #[serde(default)]
    pub has_music: bool,
    #[serde(default)]
    pub song: Option<Song>,
    /// What the play key can do with it.
    #[serde(default)]
    pub can: Vec<Press>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoundKind {
    Music,
    Call,
    Game,
    /// What Home sounds like in 3D.
    Town,
    App,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Song {
    pub title: String,
    #[serde(default)]
    pub by: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Press {
    Play,
    Pause,
    Next,
    Previous,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mixer {
    /// From 0 to 1: the main volume and mute, for something that isn't among the sounds yet.
    pub main: f64,
    pub sounds: Vec<Level>,
    /// The one the play key and the small player are for.
    pub now: Option<String>,
    /// By name. None is whichever Windows uses.
    pub speakers: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Level {
    pub sound: Sound,
    /// Its own, from 0 to 100, as the user set it.
    pub volume: f64,
    pub is_muted: bool,
    /// How loud to play it, from 0 to 1, with everything counted in.
    pub level: f64,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            main: 1.0,
            sounds: Vec::new(),
            now: None,
            speakers: None,
        }
    }
}

impl Mixer {
    /// How loud to play it, from 0 to 1, whether or not it is known yet.
    pub fn plays_at(&self, id: &str) -> f64 {
        self.level(id).map_or(self.main, |level| level.level)
    }

    pub fn level(&self, id: &str) -> Option<&Level> {
        self.sounds.iter().find(|level| level.sound.id == id)
    }
}

/// For a web view, to run in every page before the page's own code. Nothing is heard until
/// the page is told a level.
pub const IN_PAGE: &str = include_str!("sound.js");

/// Lets a page of the web view use the speakers that were chosen, and nothing more. For
/// `CallDevToolsProtocolMethod`, with what goes with it.
pub const SPEAKERS_LEAVE: (&str, &str) = (
    "Browser.setPermission",
    r#"{"permission":{"name":"speaker-selection"},"setting":"granted"}"#,
);

/// What a page with `IN_PAGE` says to whoever shows it.
#[derive(Debug, Clone, PartialEq)]
pub enum FromPage {
    /// Its level, with `tell_page`.
    Wants,
    Song(PageSong),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PageSong {
    #[serde(flatten)]
    pub song: Song,
    pub is_playing: bool,
    pub can: Vec<Press>,
}

/// None when it is about something else.
pub fn from_page(words: &str) -> Option<FromPage> {
    let words = words.strip_prefix("bombers:")?;
    if words == "sound" {
        return Some(FromPage::Wants);
    }
    let song = serde_json::from_str(words.strip_prefix("song ")?);
    song.ok().map(FromPage::Song)
}

/// To run in the page.
pub fn tell_page(level: f64, speakers: Option<&str>) -> String {
    let told = serde_json::json!({ "level": level, "speakers": speakers });
    format!("window.bombersSound?.hear({told})")
}

/// To run in the page.
pub fn press_in_page(press: Press) -> String {
    let press = serde_json::json!(press);
    format!("window.bombersSound?.press({press})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_understood_and_nothing_else_is_taken_for_one() {
        assert_eq!(from_page("bombers:sound"), Some(FromPage::Wants));
        assert_eq!(from_page("bombers:drew"), None);
        assert_eq!(from_page("bombers:song not a song"), None);
        let words =
            r#"bombers:song {"title":"One","by":"Two","is_playing":true,"can":["pause","next"]}"#;
        let song = PageSong {
            song: Song {
                title: "One".into(),
                by: "Two".into(),
            },
            is_playing: true,
            can: vec![Press::Pause, Press::Next],
        };
        assert_eq!(from_page(words), Some(FromPage::Song(song)));
    }

    #[test]
    fn a_name_can_hold_anything() {
        let told = tell_page(0.5, Some(r#"My "good" ones"#));
        assert!(told.contains(r#""My \"good\" ones""#), "{told}");
        assert_eq!(
            press_in_page(Press::Next),
            r#"window.bombersSound?.press("next")"#
        );
    }
}
