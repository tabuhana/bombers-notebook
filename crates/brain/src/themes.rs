//! Themes. One is a folder with a `colors.toml`, read just as Omarchy writes it.
//! Nothing in a theme's folder is ever run.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use shared::{Colour, MadeOf, Palette, Theme};

use crate::settings;

/// The look Bombers comes with.
pub const FIRST: &str = "happy-mask";

macro_rules! built_in {
    ($($id:literal),* $(,)?) => {
        const BUILT_IN: &[(&str, &str)] = &[
            $(($id, include_str!(concat!("../../../themes/", $id, "/colors.toml")))),*
        ];
    };
}

built_in!(
    "happy-mask",
    "glass",
    "acrylic",
    "afterglow",
    "anduril-bluechip",
    "catppuccin",
    "catppuccin-latte",
    "ethereal",
    "everforest",
    "flexoki-light",
    "gruvbox",
    "hackerman",
    "harbour",
    "jade-horse",
    "kanagawa",
    "last-horizon",
    "lumon",
    "lupine",
    "matte-black",
    "miasma",
    "nord",
    "porch",
    "ristretto",
    "rose-pine",
    "sea-wall",
    "solitude",
    "starship",
    "tokyo-night",
    "vantablack",
    "white",
);

/// The built-in ones that say what items are made of. Omarchy has nothing for that.
const SAY: &[(&str, &str)] = &[
    (
        "glass",
        include_str!("../../../themes/glass/happy-mask.toml"),
    ),
    (
        "acrylic",
        include_str!("../../../themes/acrylic/happy-mask.toml"),
    ),
];

type Names = HashMap<String, String>;

/// The built-in ones, then those in the folder, and what couldn't be read. One in the
/// folder takes the place of a built-in one of the same name.
pub fn all(folder: &Path) -> (Vec<Theme>, Vec<String>) {
    let (mut all, mut troubles) = (Vec::<Theme>::new(), Vec::new());
    let mut add = |id: &str, names: Result<Names>, says: Option<&str>| {
        let made_of = says.map(made_of).transpose().unwrap_or_else(|why| {
            troubles.push(format!(
                "what the theme {id} is made of can't be read: {why:#}"
            ));
            None
        });
        match names.and_then(|names| theme(id, &names, made_of)) {
            Ok(theme) => match all.iter_mut().find(|known| known.id == id) {
                Some(known) => *known = theme,
                None => all.push(theme),
            },
            Err(why) => troubles.push(format!("the theme {id} can't be read: {why:#}")),
        }
    };
    for (id, text) in BUILT_IN {
        let says = SAY.iter().find(|(known, _)| known == id);
        add(id, read(text), says.map(|(_, says)| *says));
    }
    let inside = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut folders: Vec<_> = inside.map(|entry| entry.path()).collect();
    folders.sort();
    for folder in folders.into_iter().filter(|path| path.is_dir()) {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        let id = shared::typed(&name);
        let says = std::fs::read_to_string(folder.join("happy-mask.toml")).ok();
        let says = says.as_deref();
        if let Ok(text) = std::fs::read_to_string(folder.join("colors.toml")) {
            add(&id, read(&text), says);
        } else if let Ok(text) = std::fs::read_to_string(folder.join("alacritty.toml")) {
            add(&id, read_alacritty(&text), says);
        } else {
            add(&id, Err(anyhow::anyhow!("it has no colors.toml")), None);
        }
    }
    (all, troubles)
}

fn made_of(text: &str) -> Result<MadeOf> {
    let file: toml::Table = toml::from_str(text)?;
    let items = file.get("made").and_then(toml::Value::as_str);
    let items = items.context("it doesn't say made")?;
    if !settings::materials().any(|known| known == items) {
        bail!("there is no {items}");
    }
    let number = |name: &str| {
        let said = file.get(name);
        let whole = || said?.as_integer().map(|whole| whole as f64);
        let said = said.and_then(toml::Value::as_float).or_else(whole);
        said.unwrap_or(0.0).clamp(0.0, 100.0)
    };
    Ok(MadeOf {
        items: items.into(),
        glass: number("glass"),
        frost: number("frost"),
    })
}

// "tokyo-night" is Tokyo Night.
fn name(id: &str) -> String {
    let words = id.split(['-', '_']).map(|word| {
        let mut letters = word.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        first.collect::<String>() + letters.as_str()
    });
    words.collect::<Vec<_>>().join(" ")
}

fn read(text: &str) -> Result<Names> {
    let file: toml::Table = toml::from_str(text)?;
    let said = file.into_iter();
    let said = said.filter_map(|(name, value)| Some((name, value.as_str()?.to_owned())));
    Ok(said.collect())
}

// Themes from before Omarchy 4 can have only the colours of one terminal.
fn read_alacritty(text: &str) -> Result<Names> {
    const NAMES: [&str; 8] = [
        "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    ];
    let file: toml::Table = toml::from_str(text)?;
    let colours = file.get("colors").context("it has no colors")?;
    let said = |group: &str, name: &str| {
        let colour = colours.get(group)?.get(name)?.as_str()?;
        Some(colour.to_owned())
    };
    let mut names = Names::new();
    let mut put = |name: String, colour: Option<String>| {
        if let Some(colour) = colour {
            names.insert(name, colour);
        }
    };
    for (nth, name) in NAMES.into_iter().enumerate() {
        let normal = said("normal", name);
        let bright = said("bright", name).or_else(|| normal.clone());
        put(format!("color{nth}"), normal);
        put(format!("color{}", nth + 8), bright);
    }
    put("background".into(), said("primary", "background"));
    put("foreground".into(), said("primary", "foreground"));
    put("selection".into(), said("selection", "background"));
    Ok(names)
}

// What is left out comes from the same places Omarchy takes it from.
fn theme(id: &str, names: &Names, made_of: Option<MadeOf>) -> Result<Theme> {
    let said = |wanted: &[&str]| {
        let mut colours = wanted.iter().filter_map(|name| names.get(*name));
        colours.find_map(|colour| colour.parse::<Colour>().ok())
    };
    let needed = |wanted: &[&str]| said(wanted).with_context(|| format!("it has no {}", wanted[0]));
    let background = needed(&["background", "bg", "color0"])?;
    let foreground = needed(&["foreground", "fg", "color7"])?;
    let dark_background = said(&["dark_background", "dark_bg"]).unwrap_or(background);
    let dark_foreground = said(&["dark_foreground", "dark_fg", "color8"]).unwrap_or(foreground);
    let blue = said(&["blue", "color4"]);
    let accent = said(&["accent"]).or(blue).unwrap_or(foreground);
    let blue = blue.unwrap_or(accent);
    let red = said(&["red", "color1"]).unwrap_or(accent);
    let green = said(&["green", "color2"]).unwrap_or(accent);
    let yellow = said(&["yellow", "color3"]).unwrap_or(accent);
    let magenta = said(&["magenta", "purple", "color5"]).unwrap_or(accent);
    let cyan = said(&["cyan", "color6"]).unwrap_or(blue);
    let orange = said(&["orange"]).unwrap_or(yellow);
    let mode = names.get("mode").or_else(|| names.get("theme_type"));
    Ok(Theme {
        id: id.into(),
        name: name(id),
        made_of,
        is_light: mode.map_or_else(|| is_light(background), |mode| mode == "light"),
        palette: Palette {
            accent,
            selection: said(&["selection", "selection_background", "color8", "color0"])
                .unwrap_or(background),
            muted: said(&["muted", "color8"]).unwrap_or(dark_foreground),
            background,
            dark_background,
            darker_background: said(&["darker_background", "darker_bg"]).unwrap_or(dark_background),
            lighter_background: said(&["lighter_background", "lighter_bg", "color0"])
                .unwrap_or(background),
            foreground,
            dark_foreground,
            light_foreground: said(&["light_foreground", "light_fg"]).unwrap_or(foreground),
            bright_foreground: said(&["bright_foreground", "bright_fg", "color15"])
                .unwrap_or(foreground),
            red,
            orange,
            yellow,
            green,
            cyan,
            blue,
            magenta,
            brown: said(&["brown"]).unwrap_or(orange),
            bright_red: said(&["bright_red", "color9"]).unwrap_or(red),
            bright_green: said(&["bright_green", "color10"]).unwrap_or(green),
            bright_yellow: said(&["bright_yellow", "color11"]).unwrap_or(yellow),
            bright_blue: said(&["bright_blue", "color12"]).unwrap_or(blue),
            bright_magenta: said(&["bright_magenta", "bright_purple", "color13"])
                .unwrap_or(magenta),
            bright_cyan: said(&["bright_cyan", "color14"]).unwrap_or(cyan),
            ground: said(&["ground"]),
            sky: said(&["sky"]),
        },
    })
}

fn is_light(Colour(colour): Colour) -> bool {
    let [_, red, green, blue] = colour.to_be_bytes();
    u32::from(red) + u32::from(green) + u32::from(blue) > 382
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_theme_can_be_read() {
        let (themes, troubles) = all(Path::new("no such folder"));
        assert_eq!(troubles, [""; 0]);
        assert_eq!(themes.len(), BUILT_IN.len());
        let nord = themes.iter().find(|theme| theme.id == "nord").unwrap();
        assert_eq!(nord.name, "Nord");
        assert_eq!(nord.palette.accent, Colour(0x0081_a1c1));
        assert_eq!(nord.palette.cyan, Colour(0x0088_c0d0));
        assert!(!nord.is_light);
        assert!(themes.iter().any(|theme| theme.name == "Tokyo Night"));
        assert_eq!(nord.made_of, None);
        let made_of = |id: &str| {
            let theme = themes.iter().find(|theme| theme.id == id).unwrap();
            theme.made_of.clone().unwrap()
        };
        assert_eq!(made_of("glass").items, "glass");
        assert_eq!(
            (made_of("glass").glass, made_of("glass").frost),
            (100.0, 8.0)
        );
        assert_eq!(made_of("acrylic").frost, 85.0);
    }

    #[test]
    fn only_a_theme_from_a_painting_has_a_ground_and_a_sky() {
        let (themes, _) = all(Path::new("no such folder"));
        let with = |theme: &&Theme| theme.palette.ground.is_some() || theme.palette.sky.is_some();
        let with: Vec<_> = themes.iter().filter(with).collect();
        let ids: Vec<_> = with.iter().map(|theme| theme.id.as_str()).collect();
        assert_eq!(ids, ["harbour", "porch", "sea-wall"]);
        assert!(with.iter().all(|theme| theme.is_light));
        let wall = with[2];
        assert_eq!(wall.name, "Sea Wall");
        assert_eq!(wall.palette.ground, Some(Colour(0x00ea_d7b4)));
        assert_eq!(wall.palette.sky, Some(Colour(0x0058_a9f5)));

        // The window gets them, and a theme without them is sent as it always was.
        let sent = serde_json::to_value(wall).unwrap();
        assert_eq!(sent["palette"]["sky"], "#58a9f5");
        assert_eq!(serde_json::from_value::<Theme>(sent).unwrap(), *wall);
        let nord = themes.iter().find(|theme| theme.id == "nord").unwrap();
        let sent = serde_json::to_value(nord).unwrap();
        assert_eq!(sent["palette"].get("ground"), None);
        assert_eq!(serde_json::from_value::<Theme>(sent).unwrap(), *nord);
    }

    #[test]
    fn a_theme_made_of_something_unknown_keeps_its_colours() {
        let folder = tempfile::tempdir().unwrap();
        let own = folder.path().join("wooden");
        std::fs::create_dir(&own).unwrap();
        let colours = "background = '#000000'\nforeground = '#ffffff'";
        std::fs::write(own.join("colors.toml"), colours).unwrap();
        std::fs::write(own.join("happy-mask.toml"), "made = 'wood'").unwrap();
        let (themes, troubles) = all(folder.path());

        let wooden = themes.iter().find(|theme| theme.id == "wooden").unwrap();
        assert_eq!(wooden.made_of, None);
        assert!(troubles[0].contains("there is no wood"), "{troubles:?}");
    }

    #[test]
    fn older_themes_are_read_too() {
        let short = "bg = '#101010'\nfg = '#eeeeee'\ncolor4 = '#4488ff'\ncolor3 = '#ddaa33'";
        let short = theme("short", &read(short).unwrap(), None).unwrap();
        assert_eq!(short.palette.accent, Colour(0x0044_88ff));
        assert_eq!(short.palette.orange, Colour(0x00dd_aa33));
        assert!(!short.is_light);

        let terminal = "[colors.primary]\nbackground = '0xfafafa'\nforeground = '#222222'\n\
                        [colors]\nnormal.red = '#cc0000'\nnormal.blue = '#0055cc'";
        let terminal = theme("terminal", &read_alacritty(terminal).unwrap(), None).unwrap();
        assert_eq!(terminal.palette.red, Colour(0x00cc_0000));
        assert_eq!(terminal.palette.bright_red, Colour(0x00cc_0000));
        assert_eq!(terminal.palette.accent, Colour(0x0000_55cc));
        assert!(terminal.is_light);
    }

    #[test]
    fn your_own_themes_are_added_and_a_broken_one_is_named() {
        let folder = tempfile::tempdir().unwrap();
        let put = |name: &str, text: &str| {
            let own = folder.path().join(name);
            std::fs::create_dir(&own).unwrap();
            std::fs::write(own.join("colors.toml"), text).unwrap();
        };
        put("My Own", "background = '#000000'\nforeground = '#ffffff'");
        put("nord", "background = '#010203'\nforeground = '#ffffff'");
        put("broken", "accent = '#ffffff'");
        let (themes, troubles) = all(folder.path());

        assert_eq!(themes.len(), BUILT_IN.len() + 1);
        assert!(themes.iter().any(|theme| theme.id == "my-own"));
        let nord = themes.iter().find(|theme| theme.id == "nord").unwrap();
        assert_eq!(nord.palette.background, Colour(0x0001_0203));
        assert_eq!(
            troubles,
            ["the theme broken can't be read: it has no background"]
        );
    }
}
