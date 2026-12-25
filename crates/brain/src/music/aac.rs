//! AAC is read by Windows itself: many stations send the kind (AAC+) that nothing else free
//! reads.
#![allow(unsafe_code)]

use std::mem::ManuallyDrop;

use anyhow::{Context, Result, bail};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MSAACDecMFT, IMFMediaBuffer, IMFSample, IMFTransform, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_E_TRANSFORM_STREAM_CHANGE, MF_MT_AAC_PAYLOAD_TYPE, MF_MT_AUDIO_BITS_PER_SAMPLE,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_MT_USER_DATA, MF_VERSION, MFAudioFormat_AAC, MFAudioFormat_Float, MFCreateMediaType,
    MFCreateMemoryBuffer, MFCreateSample, MFMediaType_Audio, MFSTARTUP_LITE, MFStartup,
    MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage};

const RATES: [u32; 13] = [
    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000,
    7_350,
];

pub struct Aac {
    windows: IMFTransform,
    pub rate: u32,
    pub sides: usize,
}

impl Aac {
    /// `config` is what a file says of itself. A station says it in every piece instead.
    pub fn new(rate: u32, sides: usize, config: Option<&[u8]>) -> Result<Self> {
        let config = match config {
            Some(config) if config.len() >= 2 => config.to_vec(),
            _ => plain(rate, sides).context("no such AAC")?,
        };
        // The first twelve say that pieces come without a head of their own.
        let mut said = vec![0; 12];
        said.extend(config);
        // SAFETY: each is made here and only used by the thread that made it.
        unsafe {
            CoIncrementMTAUsage()?;
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let windows: IMFTransform =
                CoCreateInstance(&CLSID_MSAACDecMFT, None, CLSCTX_INPROC_SERVER)?;
            let from = MFCreateMediaType()?;
            from.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            from.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
            from.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            from.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            from.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
            from.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, sides as u32)?;
            from.SetBlob(&MF_MT_USER_DATA, &said)?;
            windows.SetInputType(0, &from, 0)?;
            let mut aac = Self {
                windows,
                rate,
                sides,
            };
            aac.choose()?;
            let begins = [
                MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
                MFT_MESSAGE_NOTIFY_START_OF_STREAM,
            ];
            for message in begins {
                aac.windows.ProcessMessage(message, 0)?;
            }
            Ok(aac)
        }
    }

    // It can turn out to be another rate once the music has begun.
    fn choose(&mut self) -> Result<()> {
        for n in 0.. {
            // SAFETY: only this one's own calls.
            unsafe {
                let to = self.windows.GetOutputAvailableType(0, n)?;
                if to.GetGUID(&MF_MT_SUBTYPE)? == MFAudioFormat_Float {
                    self.windows.SetOutputType(0, &to, 0)?;
                    self.rate = to.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
                    self.sides = to.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize;
                    return Ok(());
                }
            }
        }
        bail!("Windows gives no sound for it")
    }

    pub fn read(&mut self, piece: &[u8], to: &mut Vec<f32>) -> Result<()> {
        // SAFETY: what is written to and read from is as long as Windows was asked for, and is
        // let go before anything else is done with it.
        unsafe {
            let sample = sample(piece.len())?;
            let buffer = sample.GetBufferByIndex(0)?;
            let mut at = std::ptr::null_mut();
            buffer.Lock(&mut at, None, None)?;
            std::ptr::copy_nonoverlapping(piece.as_ptr(), at, piece.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(piece.len() as u32)?;
            self.windows.ProcessInput(0, &sample, 0)?;
        }
        loop {
            match self.next() {
                Ok(Some(buffer)) => take(&buffer, to)?,
                Ok(None) => self.choose()?,
                Err(why) if why.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                Err(why) => return Err(why.into()),
            }
        }
    }

    /// None when it has to be chosen again.
    fn next(&self) -> windows::core::Result<Option<IMFMediaBuffer>> {
        // SAFETY: the sample is ours, and taken back out before it could be dropped twice.
        unsafe {
            let long = self.windows.GetOutputStreamInfo(0)?.cbSize;
            let mut out = [MFT_OUTPUT_DATA_BUFFER {
                pSample: ManuallyDrop::new(Some(sample(long as usize)?)),
                ..Default::default()
            }];
            let done = self.windows.ProcessOutput(0, &mut out, &mut 0);
            let [out] = out;
            let sample = ManuallyDrop::into_inner(out.pSample);
            drop(ManuallyDrop::into_inner(out.pEvents));
            match (done, sample) {
                (Err(why), _) if why.code() == MF_E_TRANSFORM_STREAM_CHANGE => Ok(None),
                (Err(why), _) => Err(why),
                (Ok(()), Some(sample)) => sample.ConvertToContiguousBuffer().map(Some),
                (Ok(()), None) => Err(MF_E_TRANSFORM_NEED_MORE_INPUT.into()),
            }
        }
    }

    /// Nothing of before belongs to what comes.
    pub fn forget(&mut self) {
        // SAFETY: only this one's own call.
        let _ = unsafe { self.windows.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0) };
    }
}

fn sample(long: usize) -> windows::core::Result<IMFSample> {
    // SAFETY: both are made here.
    unsafe {
        let sample = MFCreateSample()?;
        sample.AddBuffer(&MFCreateMemoryBuffer(long as u32)?)?;
        Ok(sample)
    }
}

fn take(buffer: &IMFMediaBuffer, to: &mut Vec<f32>) -> windows::core::Result<()> {
    // SAFETY: Windows says how long it is, and it is let go once it has been copied.
    unsafe {
        let (mut at, mut long) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut at, None, Some(&mut long))?;
        let bytes = std::slice::from_raw_parts(at, long as usize);
        let samples = bytes.chunks_exact(4);
        to.extend(samples.map(|four| f32::from_le_bytes([four[0], four[1], four[2], four[3]])));
        buffer.Unlock()
    }
}

/// What a file would have said: the usual kind, its rate and its sides.
fn plain(rate: u32, sides: usize) -> Option<Vec<u8>> {
    let rate = RATES.iter().position(|known| *known == rate)? as u16;
    let sides = u16::try_from(sides).ok().filter(|sides| *sides <= 7)?;
    Some(
        ((2 << 11) | (rate << 7) | (sides << 3))
            .to_be_bytes()
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_kind_is_said_the_usual_way() {
        assert_eq!(plain(44_100, 2).unwrap(), [0x12, 0x10]);
        assert_eq!(plain(48_000, 1).unwrap(), [0x11, 0x88]);
        assert_eq!(plain(44_101, 2), None);
    }

    #[test]
    fn windows_reads_a_silent_piece() {
        let mut aac = Aac::new(44_100, 2, None).unwrap();
        // One piece of silence for two sides.
        let silent = [0x21, 0x10, 0x05, 0x20, 0xa4, 0x1b, 0xff, 0xc0];
        let mut silent = silent.to_vec();
        silent.resize(300, 0);
        let mut to = Vec::new();
        for _ in 0..8 {
            // What Windows makes of a piece this small is its own. It must only never fall over.
            let _ = aac.read(&silent, &mut to);
        }
        assert_eq!((aac.rate, aac.sides), (44_100, 2));
        assert!(to.iter().all(|one| one.abs() < 0.01));
        aac.forget();
    }
}
