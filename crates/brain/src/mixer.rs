//! Who can be heard, how loud each should be, and which one the play key is for.

use shared::{Choice, Level, Mixer, Press, Sound, SoundKind};

use crate::settings::Settings;

/// Of its own level, while someone is talking.
const UNDER_A_CALL: f64 = 0.25;
/// The town's, while anything else plays.
const UNDER_THE_REST: f64 = 0.35;

#[derive(Default)]
pub struct Sounds {
    all: Vec<Held>,
    /// Goes up each time something starts to play.
    began: u64,
}

struct Held {
    who: u64,
    sound: Sound,
    began: u64,
    /// Stopped for a game, and goes on after it.
    rests: bool,
}

/// A press, and whose sound it is for.
pub type Pressed = (u64, String, Press);

impl Sounds {
    /// Everything `who` has that can be heard, in place of what it said before.
    pub fn said(&mut self, who: u64, sounds: Vec<Sound>) -> Vec<Pressed> {
        let had_music = self.has_game_music();
        let mut now = Vec::new();
        for sound in sounds {
            let was = self.all.iter();
            let mut was = was.filter(|held| held.who == who && held.sound.id == sound.id);
            let was = was.next();
            let was_playing = was.is_some_and(|was| was.sound.is_playing);
            let mut held = Held {
                who,
                began: was.map_or(0, |was| was.began),
                // Playing again by hand is not something to undo later.
                rests: was.is_some_and(|was| was.rests) && (was_playing || !sound.is_playing),
                sound,
            };
            if held.sound.is_playing && !was_playing {
                self.began += 1;
                held.began = self.began;
            }
            now.push(held);
        }
        self.all.retain(|held| held.who != who);
        self.all.extend(now);
        self.all
            .sort_by(|a, b| (&a.sound.id, a.who).cmp(&(&b.sound.id, b.who)));
        self.make_way(had_music)
    }

    pub fn left(&mut self, who: u64) -> Vec<Pressed> {
        self.said(who, Vec::new())
    }

    /// What can have a level of its own.
    pub fn choices(&self) -> Vec<Choice> {
        let mut choices: Vec<_> = self.all.iter().map(|held| &held.sound).collect();
        choices.dedup_by(|a, b| a.id == b.id);
        let choices = choices.into_iter();
        choices
            .map(|sound| Choice::new(&sound.id, &sound.name, ""))
            .collect()
    }

    pub fn mixer(&self, settings: &Settings, speakers: Option<String>) -> Mixer {
        let main = match settings.is_muted(None) {
            true => 0.0,
            false => heard(settings.volume(None)),
        };
        let level = |held: &Held| {
            let id = Some(held.sound.id.as_str());
            let (volume, is_muted) = (settings.volume(id), settings.is_muted(id));
            let own = if is_muted { 0.0 } else { heard(volume) };
            Level {
                sound: held.sound.clone(),
                volume,
                is_muted,
                level: main * own * self.share(held),
            }
        };
        Mixer {
            main,
            sounds: self.all.iter().map(level).collect(),
            now: self.now().map(|held| held.sound.id.clone()),
            speakers,
        }
    }

    /// What the play key is for: what plays, or what played last.
    pub fn playing(&self) -> Option<&Sound> {
        self.now().map(|held| &held.sound)
    }

    /// Play and pause are one key.
    pub fn play_or_pause(&self) -> Option<Pressed> {
        let is_playing = self.now()?.sound.is_playing;
        self.press(if is_playing {
            Press::Pause
        } else {
            Press::Play
        })
    }

    pub fn press(&self, press: Press) -> Option<Pressed> {
        let now = self.now()?;
        let can = now.sound.can.contains(&press);
        can.then(|| (now.who, now.sound.id.clone(), press))
    }

    fn now(&self) -> Option<&Held> {
        let can = |held: &&Held| {
            let can = &held.sound.can;
            can.contains(&Press::Play) || can.contains(&Press::Pause)
        };
        let all = self.all.iter().filter(can);
        all.max_by_key(|held| (held.sound.is_playing, held.began))
    }

    fn has_game_music(&self) -> bool {
        self.all.iter().any(|held| held.sound.has_music)
    }

    // Two kinds of music at once is never what anyone wants.
    fn make_way(&mut self, had_music: bool) -> Vec<Pressed> {
        let has_music = self.has_game_music();
        if has_music == had_music {
            return Vec::new();
        }
        let mut presses = Vec::new();
        for held in &mut self.all {
            let press = match held.sound.kind {
                SoundKind::Music if has_music && held.sound.is_playing => Press::Pause,
                SoundKind::Music if !has_music && held.rests => Press::Play,
                _ => continue,
            };
            held.rests = has_music;
            presses.push((held.who, held.sound.id.clone(), press));
        }
        presses
    }

    fn share(&self, held: &Held) -> f64 {
        use SoundKind::{Call, Music, Town};
        let plays = |is: &dyn Fn(SoundKind) -> bool| {
            let mut all = self.all.iter().map(|held| &held.sound);
            all.any(|sound| sound.is_playing && is(sound.kind))
        };
        match held.sound.kind {
            Music | Town if plays(&|kind| kind == Call) => UNDER_A_CALL,
            Town if plays(&|kind| kind != Town) => UNDER_THE_REST,
            _ => 1.0,
        }
    }
}

/// Half on the slider should sound like half, and ears don't count evenly.
fn heard(volume: f64) -> f64 {
    (volume / 100.0).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{self, Settings};
    use shared::Value;

    fn sound(id: &str, kind: SoundKind, is_playing: bool) -> Sound {
        Sound {
            id: id.into(),
            name: id.into(),
            kind,
            is_playing,
            has_music: false,
            song: None,
            can: match kind {
                SoundKind::Music | SoundKind::App => vec![Press::Play, Press::Pause],
                _ => Vec::new(),
            },
        }
    }

    fn settings() -> (tempfile::TempDir, Settings) {
        let folder = tempfile::tempdir().unwrap();
        let settings = Settings::open(folder.path()).unwrap();
        (folder, settings)
    }

    #[test]
    fn everything_counts_in_a_level() {
        let (_folder, mut settings) = settings();
        let mut sounds = Sounds::default();
        sounds.said(1, vec![sound("game", SoundKind::Game, true)]);
        let level = |settings: &Settings| {
            let mixer = sounds.mixer(settings, None);
            mixer.plays_at("game")
        };
        let unknown = |settings: &Settings| sounds.mixer(settings, None).plays_at("new");
        assert_eq!(level(&settings), 1.0);
        settings.choose_for(settings::VOLUME, "game", Some(&Value::Number(50.0)));
        assert_eq!(level(&settings), 0.25);
        let volume = settings::find(settings::VOLUME).unwrap();
        settings.choose(volume, &Value::Number(50.0));
        assert_eq!(level(&settings), 0.0625);
        assert_eq!(unknown(&settings), 0.25);
        settings.choose_for(settings::MUTE, "game", Some(&Value::Word("on".into())));
        assert_eq!(level(&settings), 0.0);
        settings.choose_for(settings::MUTE, "game", None);
        let mute = settings::find(settings::MUTE).unwrap();
        settings.choose(mute, &Value::Word("on".into()));
        assert_eq!(level(&settings), 0.0);
        assert_eq!(unknown(&settings), 0.0);
    }

    #[test]
    fn music_is_quieter_for_a_call_and_the_town_for_everything() {
        let (_folder, settings) = settings();
        let mut sounds = Sounds::default();
        let mut levels = |call: bool, music: bool| {
            sounds.said(1, vec![sound("town", SoundKind::Town, true)]);
            sounds.said(2, vec![sound("music", SoundKind::Music, music)]);
            sounds.said(3, vec![sound("call", SoundKind::Call, call)]);
            let mixer = sounds.mixer(&settings, None);
            ["town", "music", "call"].map(|id| mixer.level(id).unwrap().level)
        };
        assert_eq!(levels(false, false), [1.0, 1.0, 1.0]);
        assert_eq!(levels(false, true), [UNDER_THE_REST, 1.0, 1.0]);
        assert_eq!(levels(true, true), [UNDER_A_CALL, UNDER_A_CALL, 1.0]);
    }

    #[test]
    fn music_stops_for_a_game_with_its_own_and_goes_on_after_it() {
        let music = |is_playing| vec![sound("music", SoundKind::Music, is_playing)];
        let game = || {
            let mut game = sound("game", SoundKind::Game, true);
            game.has_music = true;
            vec![game]
        };
        let pressed = |press| vec![(1, "music".to_owned(), press)];

        let mut sounds = Sounds::default();
        sounds.said(1, music(true));
        assert_eq!(sounds.said(2, game()), pressed(Press::Pause));
        // News from before it has stopped.
        assert_eq!(sounds.said(1, music(true)), []);
        assert_eq!(sounds.said(1, music(false)), []);
        assert_eq!(sounds.said(2, game()), []);
        assert_eq!(sounds.left(2), pressed(Press::Play));

        // Started again by hand, it is left alone.
        sounds.said(1, music(true));
        assert_eq!(sounds.said(2, game()), pressed(Press::Pause));
        sounds.said(1, music(false));
        sounds.said(1, music(true));
        assert_eq!(sounds.left(2), []);

        // It was already quiet.
        sounds.said(1, music(false));
        assert_eq!(sounds.said(2, game()), []);
        assert_eq!(sounds.left(2), []);
    }

    #[test]
    fn the_play_key_is_for_what_plays_or_played_last() {
        let mut sounds = Sounds::default();
        assert_eq!(sounds.play_or_pause(), None);
        sounds.said(1, vec![sound("music", SoundKind::Music, true)]);
        sounds.said(2, vec![sound("game", SoundKind::Game, true)]);
        let is = |sounds: &Sounds, id: &str, press| {
            let (_, for_id, does) = sounds.play_or_pause().unwrap();
            assert_eq!((for_id.as_str(), does), (id, press));
        };
        is(&sounds, "music", Press::Pause);
        sounds.said(3, vec![sound("video", SoundKind::App, true)]);
        is(&sounds, "video", Press::Pause);
        sounds.said(3, vec![sound("video", SoundKind::App, false)]);
        is(&sounds, "music", Press::Pause);
        sounds.said(1, vec![sound("music", SoundKind::Music, false)]);
        is(&sounds, "video", Press::Play);
        assert_eq!(sounds.press(Press::Next), None);
        sounds.left(3);
        is(&sounds, "music", Press::Play);
    }
}
