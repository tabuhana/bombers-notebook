//! A file or a station, as sound at the one rate, both sides.

use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::audio::well_known::CODEC_ID_AAC;
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::packet::Packet;
use symphonia::core::units::{Time, TimeBase};

use super::RATE;
use super::aac::Aac;
use super::files;
use super::net::{Net, Remote, Said, is_address};
use super::resample::Resample;

const NOT_THERE: &str = "The file isn't there any more";
const NO_MUSIC: &str = "There is no music in it that can be played";
/// So many broken pieces in a row are not a bad moment any more.
const BROKEN: u32 = 200;

type Trouble = String;

pub struct Source {
    format: Box<dyn FormatReader>,
    reads: Reads,
    track: u32,
    time_base: Option<TimeBase>,
    /// In seconds. A station has none.
    pub length: Option<f64>,
    pub is_live: bool,
    rate: u32,
    resample: Option<Resample>,
}

enum Reads {
    Symphonia(Box<dyn AudioDecoder>),
    Windows(Aac),
}

impl Source {
    pub fn open(
        from: &str,
        net: &Net,
        say: impl Fn(Said) + Send + 'static,
    ) -> Result<Self, Trouble> {
        let mut hint = Hint::new();
        let (source, is_live): (Box<dyn MediaSource>, bool) = if is_address(from) {
            let remote = Remote::open(net, from, say)?;
            let kind = remote.kind.split(';').next().unwrap_or_default().trim();
            hint.mime_type(match kind {
                "audio/aacp" | "audio/x-aac" => "audio/aac",
                kind => kind,
            });
            let is_live = remote.is_live();
            (Box::new(remote), is_live)
        } else {
            let end = Path::new(from).extension().and_then(|end| end.to_str());
            if let Some(end) = end {
                hint.with_extension(end);
            }
            (Box::new(File::open(from).map_err(|_| NOT_THERE)?), false)
        };
        let stream = MediaSourceStream::new(source, Default::default());
        let format = symphonia::default::get_probe()
            .probe(&hint, stream, Default::default(), Default::default())
            .map_err(|_| NO_MUSIC)?;
        let (reads, track, time_base) = reads(format.as_ref())?;
        let length = files::length(format.as_ref()).filter(|_| !is_live);
        Ok(Self {
            format,
            reads,
            track,
            time_base,
            length,
            is_live,
            rate: RATE,
            resample: None,
        })
    }

    /// The next bit of it, and how many seconds that is. None at the end.
    pub fn next(&mut self, to: &mut Vec<f32>) -> Result<Option<f64>, Trouble> {
        let mut broken = 0;
        let mut samples = Vec::new();
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(None),
                // The next song of a station can be told as a new beginning.
                Err(Error::ResetRequired) => {
                    (self.reads, self.track, self.time_base) = reads(self.format.as_ref())?;
                    continue;
                }
                // It ends there, whatever it was going to be.
                Err(Error::IoError(_)) => return Ok(None),
                Err(_) if broken < BROKEN => {
                    broken += 1;
                    continue;
                }
                Err(_) => return Err(NO_MUSIC.into()),
            };
            if packet.track_id != self.track {
                continue;
            }
            let read = self.reads.read(&packet, &mut samples);
            let Some((rate, sides)) = read.filter(|(rate, sides)| *rate > 0 && *sides > 0) else {
                broken += 1;
                if broken > BROKEN {
                    return Err(NO_MUSIC.into());
                }
                continue;
            };
            if samples.is_empty() {
                continue;
            }
            if rate != self.rate {
                (self.rate, self.resample) = (rate, Resample::new(rate));
            }
            let seconds = (samples.len() / sides) as f64 / f64::from(rate);
            let both = both(&samples, sides);
            match &mut self.resample {
                Some(resample) => resample.change(&both, to),
                None => to.extend(both),
            }
            return Ok(Some(seconds));
        }
    }

    /// Gives where it really is now.
    pub fn seek(&mut self, seconds: f64) -> Option<f64> {
        let end = self
            .length
            .map_or(f64::MAX, |length| (length - 0.1).max(0.0));
        let time = Time::try_from_secs_f64(seconds.clamp(0.0, end))?;
        let to = SeekTo::Time {
            time,
            track_id: Some(self.track),
        };
        let found = self.format.seek(SeekMode::Accurate, to).ok()?;
        match &mut self.reads {
            Reads::Symphonia(reads) => reads.reset(),
            Reads::Windows(aac) => aac.forget(),
        }
        self.resample = Resample::new(self.rate);
        let at = self.time_base?.calc_time(found.actual_ts)?;
        Some(at.as_secs_f64())
    }
}

impl Reads {
    /// The rate, and how many sides there are. None for a broken piece.
    fn read(&mut self, packet: &Packet, to: &mut Vec<f32>) -> Option<(u32, usize)> {
        match self {
            Self::Symphonia(reads) => {
                let sound = reads.decode(packet).ok()?;
                sound.copy_to_vec_interleaved(to);
                Some((sound.spec().rate(), sound.spec().channels().count()))
            }
            Self::Windows(aac) => {
                to.clear();
                aac.read(&packet.data, to).ok()?;
                Some((aac.rate, aac.sides))
            }
        }
    }
}

fn reads(format: &dyn FormatReader) -> Result<(Reads, u32, Option<TimeBase>), Trouble> {
    let track = format.default_track(TrackType::Audio).ok_or(NO_MUSIC)?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio());
    let params: &AudioCodecParameters = params.ok_or(NO_MUSIC)?;
    let reads = if params.codec == CODEC_ID_AAC {
        let sides = params.channels.as_ref().map_or(2, |sides| sides.count());
        let rate = params.sample_rate.unwrap_or(44_100);
        let aac = Aac::new(rate, sides, params.extra_data.as_deref());
        Reads::Windows(aac.map_err(|_| NO_MUSIC)?)
    } else {
        let made = symphonia::default::get_codecs().make_audio_decoder(params, &Default::default());
        Reads::Symphonia(made.map_err(|_| NO_MUSIC)?)
    };
    Ok((reads, track.id, track.time_base))
}

/// However many sides it has, as left and right.
fn both(samples: &[f32], sides: usize) -> Vec<f32> {
    match sides {
        1 => samples.iter().flat_map(|one| [*one, *one]).collect(),
        2 => samples.to_vec(),
        _ => {
            // Left, right, the middle, the deep one, and then pairs from behind.
            let pair = |all: &[f32]| {
                let rest = all.get(4..).unwrap_or_default();
                let side = |n: usize| {
                    let behind: f32 = rest.iter().skip(n).step_by(2).sum();
                    let share = 1.7 + 0.7 * (rest.len() / 2) as f32;
                    (all[n] + 0.7 * (all[2] + behind)) / share
                };
                [side(0), side(1)]
            };
            samples.chunks_exact(sides).flat_map(pair).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::tests::{pitch, wav};

    fn net() -> (tokio::runtime::Runtime, Net) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let (_, stop) = tokio::sync::watch::channel(());
        let net = Net {
            runtime: runtime.handle().clone(),
            stop,
        };
        (runtime, net)
    }

    #[test]
    fn a_file_is_read_to_its_end_and_can_be_moved_in() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("one.wav");
        let tone = (0..44_100 * 2).flat_map(|n| {
            let turn = f64::from(n) * 440.0 * std::f64::consts::TAU / 44_100.0;
            [(turn.sin() * 9_000.0) as i16; 2]
        });
        let tone: Vec<i16> = tone.collect();
        std::fs::write(&file, wav(&tone, 44_100)).unwrap();
        let (_runtime, net) = net();
        let mut source = Source::open(&file.to_string_lossy(), &net, |_| {}).unwrap();
        assert!(!source.is_live);
        assert!((source.length.unwrap() - 2.0).abs() < 0.01);
        let mut to = Vec::new();
        let mut seconds = 0.0;
        while let Some(more) = source.next(&mut to).unwrap() {
            seconds += more;
        }
        assert!((seconds - 2.0).abs() < 0.01);
        assert!((pitch(&to) - 440.0).abs() < 2.0);
        let at = source.seek(1.5).unwrap();
        assert!((at - 1.5).abs() < 0.1, "{at}");
        to.clear();
        while source.next(&mut to).unwrap().is_some() {}
        let long = to.len() as f64 / 2.0 / f64::from(RATE);
        assert!((long - (2.0 - at)).abs() < 0.05, "{long}");
    }

    #[test]
    fn what_cant_be_played_says_so() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("one.mp3");
        let (_runtime, net) = net();
        let open = || Source::open(&file.to_string_lossy(), &net, |_| {}).err();
        assert_eq!(open().unwrap(), NOT_THERE);
        std::fs::write(&file, "this is no music").unwrap();
        assert_eq!(open().unwrap(), NO_MUSIC);
    }

    #[test]
    fn every_side_is_heard_and_none_too_loud() {
        assert_eq!(both(&[0.5], 1), [0.5, 0.5]);
        assert_eq!(both(&[0.1, 0.2], 2), [0.1, 0.2]);
        let all = both(&[1.0; 6], 6);
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|one| (0.9..=1.0).contains(one)));
    }
}
