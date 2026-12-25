//! The speakers. Only while there is something to hear, so that the PC can go to sleep.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, Stream, StreamConfig};

use super::RATE;
use super::pipe::Pipe;
use crate::settings::USUAL;

const NONE: &str = "There are no speakers to play it on";
/// After a pause, before the speakers are let go.
const KEPT_FOR: Duration = Duration::from_secs(5);
const AGAIN: Duration = Duration::from_secs(2);
/// How often it is heard where nobody hears it.
const SILENTLY: Duration = Duration::from_millis(10);

pub struct Out(Sender<Order>);

enum Order {
    On(bool),
    Speakers(String),
    Broke,
    End,
}

impl Out {
    /// `say` gets why there is no sound, and None once there is.
    pub fn new(
        pipe: Arc<Pipe>,
        is_silent: bool,
        say: impl Fn(Option<String>) + Send + 'static,
    ) -> Self {
        let (tell, orders) = mpsc::channel();
        if is_silent {
            thread::spawn(move || silently(&pipe, &orders));
        } else {
            let tell = tell.clone();
            thread::spawn(move || aloud(&pipe, &orders, &tell, say));
        }
        Self(tell)
    }

    pub fn turn(&self, is_on: bool) {
        let _ = self.0.send(Order::On(is_on));
    }

    pub fn speakers(&self, id: String) {
        let _ = self.0.send(Order::Speakers(id));
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        let _ = self.0.send(Order::End);
    }
}

fn aloud(
    pipe: &Arc<Pipe>,
    orders: &Receiver<Order>,
    tell: &Sender<Order>,
    say: impl Fn(Option<String>),
) {
    let (mut is_on, mut speakers) = (false, USUAL.to_owned());
    let mut stream: Option<Stream> = None;
    let mut is_silent = false;
    loop {
        let order = match (&stream, is_on) {
            (Some(_), false) => orders.recv_timeout(KEPT_FOR),
            (None, true) => orders.recv_timeout(AGAIN),
            _ => orders.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match order {
            Ok(Order::On(now)) => is_on = now,
            Ok(Order::Speakers(id)) if id != speakers => (speakers, stream) = (id, None),
            Ok(Order::Speakers(_)) => {}
            Ok(Order::Broke) => stream = None,
            Err(RecvTimeoutError::Timeout) if !is_on => stream = None,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Order::End) | Err(RecvTimeoutError::Disconnected) => return,
        }
        if is_on && stream.is_none() {
            stream = open(pipe, &speakers, tell).ok();
            if is_silent != stream.is_none() {
                is_silent = stream.is_none();
                say(is_silent.then(|| NONE.into()));
            }
        }
    }
}

fn open(pipe: &Arc<Pipe>, speakers: &str, tell: &Sender<Order>) -> Result<Stream> {
    let host = cpal::default_host();
    let is = |device: &cpal::Device| {
        let id = device.id().map(|id| id.to_string().to_lowercase());
        id.is_ok_and(|id| id.ends_with(speakers))
    };
    let device = match speakers {
        USUAL => host.default_output_device(),
        _ => host.output_devices()?.find(is),
    };
    // Windows makes it whatever the speakers want.
    let config = StreamConfig {
        channels: 2,
        sample_rate: RATE,
        buffer_size: BufferSize::Default,
    };
    let (pipe, tell) = (pipe.clone(), tell.clone());
    let stream = device.context(NONE)?.build_output_stream(
        config,
        move |to: &mut [f32], _| pipe.read(to),
        move |why| match why.kind() {
            // It goes on by itself.
            ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied | ErrorKind::Xrun => {}
            _ => drop(tell.send(Order::Broke)),
        },
        None,
    )?;
    stream.play()?;
    Ok(stream)
}

/// As long as it would take, and with no sound at all.
fn silently(pipe: &Pipe, orders: &Receiver<Order>) {
    let (mut is_on, mut last) = (false, Instant::now());
    loop {
        match orders.recv_timeout(if is_on { SILENTLY } else { AGAIN }) {
            Ok(Order::On(now)) => (is_on, last) = (now, Instant::now()),
            Ok(Order::End) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
        }
        if is_on {
            let long = last.elapsed();
            last += long;
            let pairs = long.as_secs_f64() * f64::from(RATE);
            pipe.read(&mut vec![0.0; pairs as usize * 2]);
        }
    }
}
