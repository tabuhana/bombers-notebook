//! The play key on the keyboard, and what Windows shows of what is playing.
#![allow(unsafe_code)]

use anyhow::Result;
use shared::{Press, Song, Sound};
use windows::Foundation::TypedEventHandler;
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls as Controls,
    SystemMediaTransportControlsButton as Button,
    SystemMediaTransportControlsButtonPressedEventArgs as Pressed,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP,
};
use windows::core::{HSTRING, factory, w};

#[derive(Debug, Clone, PartialEq)]
pub struct Playing {
    song: Song,
    is_playing: bool,
    can: Vec<Press>,
}

impl Playing {
    pub fn of(sound: &Sound) -> Self {
        let named = || Song {
            title: sound.name.clone(),
            by: String::new(),
        };
        Self {
            song: sound.song.clone().unwrap_or_else(named),
            is_playing: sound.is_playing,
            can: sound.can.clone(),
        }
    }
}

/// Belongs to the thread that made it, which has to look at its messages.
pub struct PlayKey {
    /// Windows gives the key to a window, so there is one that never shows.
    window: HWND,
    controls: Controls,
}

impl PlayKey {
    pub fn new(pressed: impl Fn(Press) + Send + 'static) -> Result<Self> {
        // SAFETY: a plain window of a kind Windows has itself. It is closed when this is dropped.
        let window = unsafe {
            let (kind, name) = (w!("STATIC"), w!("Bombers"));
            let none = WINDOW_EX_STYLE::default();
            CreateWindowExW(
                none, kind, name, WS_POPUP, 0, 0, 0, 0, None, None, None, None,
            )?
        };
        // SAFETY: the window above, which is still there.
        let controls = unsafe {
            factory::<Controls, ISystemMediaTransportControlsInterop>()
                .and_then(|made| made.GetForWindow::<Controls>(window))
        };
        let controls = match controls {
            Ok(controls) => controls,
            Err(why) => {
                close(window);
                return Err(why.into());
            }
        };
        let this = Self { window, controls };
        this.controls.SetIsEnabled(false)?;
        let hears = TypedEventHandler::<Controls, Pressed>::new(move |_, event| {
            match event.as_ref().map(Pressed::Button).transpose()? {
                Some(Button::Play) => pressed(Press::Play),
                Some(Button::Pause | Button::Stop) => pressed(Press::Pause),
                Some(Button::Next) => pressed(Press::Next),
                Some(Button::Previous) => pressed(Press::Previous),
                _ => {}
            }
            Ok(())
        });
        this.controls.ButtonPressed(&hears)?;
        Ok(this)
    }

    /// With nothing to play the key belongs to other programs.
    pub fn show(&self, playing: Option<&Playing>) -> Result<()> {
        let controls = &self.controls;
        let Some(playing) = playing else {
            controls.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
            return Ok(controls.SetIsEnabled(false)?);
        };
        let can = |press| playing.can.contains(&press);
        controls.SetIsPlayEnabled(can(Press::Play))?;
        controls.SetIsPauseEnabled(can(Press::Pause))?;
        controls.SetIsNextEnabled(can(Press::Next))?;
        controls.SetIsPreviousEnabled(can(Press::Previous))?;
        let shown = controls.DisplayUpdater()?;
        shown.SetType(MediaPlaybackType::Music)?;
        let song = shown.MusicProperties()?;
        song.SetTitle(&HSTRING::from(&playing.song.title))?;
        song.SetArtist(&HSTRING::from(&playing.song.by))?;
        shown.Update()?;
        controls.SetPlaybackStatus(match playing.is_playing {
            true => MediaPlaybackStatus::Playing,
            false => MediaPlaybackStatus::Paused,
        })?;
        Ok(controls.SetIsEnabled(true)?)
    }
}

impl Drop for PlayKey {
    fn drop(&mut self) {
        let _ = self.show(None);
        close(self.window);
    }
}

fn close(window: HWND) {
    // SAFETY: it was made here, on this thread.
    let _ = unsafe { DestroyWindow(window) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as All;
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};

    fn look_at_messages() {
        let mut message = MSG::default();
        // SAFETY: the usual loop, with a message of its own.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }

    // It presses only its own: any other could start someone's music.
    #[test]
    #[ignore = "takes the PC's play key for a moment"]
    fn windows_shows_what_is_playing_and_passes_the_key_on() {
        let title = format!("Bombers test {}", std::process::id());
        let (say, hear) = channel();
        let key = PlayKey::new(move |press| say.send(press).unwrap()).unwrap();
        let playing = Playing {
            song: Song {
                title: title.clone(),
                by: "nobody".into(),
            },
            is_playing: true,
            can: vec![Press::Play, Press::Pause, Press::Next],
        };
        key.show(Some(&playing)).unwrap();

        // Its answers come while the messages are looked at, so the asking is done elsewhere.
        let (tell, told) = channel();
        std::thread::spawn(move || {
            let own = || {
                let all = All::RequestAsync().ok()?.join().ok()?.GetSessions().ok()?;
                all.into_iter().find(|one| {
                    let shown = one.TryGetMediaPropertiesAsync().and_then(|all| all.join());
                    shown.is_ok_and(|shown| shown.Title().is_ok_and(|is| is == title.as_str()))
                })
            };
            let until = Instant::now() + Duration::from_secs(5);
            while Instant::now() < until {
                if let Some(own) = own() {
                    let _ = own.TryPauseAsync().unwrap().join();
                    let _ = own.TrySkipNextAsync().unwrap().join();
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = tell.send(());
        });
        let mut heard = Vec::new();
        let until = Instant::now() + Duration::from_secs(8);
        while Instant::now() < until && heard.len() < 2 {
            look_at_messages();
            heard.extend(hear.try_recv());
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(told);
        assert_eq!(heard, [Press::Pause, Press::Next]);
    }
}
