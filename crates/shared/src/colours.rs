//! A theme's colours, by Omarchy's names, with nothing left out.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Colour(pub u32);

impl FromStr for Colour {
    type Err = String;

    fn from_str(said: &str) -> Result<Self, String> {
        let digits = said.trim();
        let digits = digits.trim_start_matches('#').trim_start_matches("0x");
        // Eight digits have how see-through it is at the end, which only Omarchy's glassy windows use.
        let six = digits.get(..6).filter(|_| matches!(digits.len(), 6 | 8));
        let number = six.and_then(|six| u32::from_str_radix(six, 16).ok());
        number
            .map(Colour)
            .ok_or_else(|| format!("{said} isn't a colour"))
    }
}

impl fmt::Display for Colour {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{:06x}", self.0)
    }
}

impl fmt::Debug for Colour {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl TryFrom<String> for Colour {
    type Error = String;

    fn try_from(said: String) -> Result<Self, String> {
        said.parse()
    }
}

impl From<Colour> for String {
    fn from(colour: Colour) -> String {
        colour.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub is_light: bool,
    pub palette: Palette,
    /// Only some themes say so.
    pub made_of: Option<MadeOf>,
}

/// What items are made of, by the ids and numbers of the settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MadeOf {
    pub items: String,
    pub glass: f64,
    pub frost: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Palette {
    pub accent: Colour,
    pub selection: Colour,
    pub muted: Colour,
    pub background: Colour,
    pub dark_background: Colour,
    pub darker_background: Colour,
    pub lighter_background: Colour,
    pub foreground: Colour,
    pub dark_foreground: Colour,
    pub light_foreground: Colour,
    pub bright_foreground: Colour,
    pub red: Colour,
    pub orange: Colour,
    pub yellow: Colour,
    pub green: Colour,
    pub cyan: Colour,
    pub blue: Colour,
    pub magenta: Colour,
    pub brown: Colour,
    pub bright_red: Colour,
    pub bright_yellow: Colour,
    pub bright_green: Colour,
    pub bright_cyan: Colour,
    pub bright_blue: Colour,
    pub bright_magenta: Colour,
    /// What a scene stands on, and its sky at noon. Omarchy has neither, and only a theme
    /// taken from a painting says them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<Colour>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky: Option<Colour>,
}
