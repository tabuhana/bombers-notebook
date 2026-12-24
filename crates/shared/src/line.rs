//! The line between the brain and whatever talks to it, on this computer.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use anyhow::Result;
use interprocess::local_socket::ListenerOptions;
use interprocess::local_socket::tokio::{Listener, Stream, prelude::*};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader, Lines, ReadBuf};

use crate::Home;

pub struct Line {
    /// The program on the other side, by the number Windows gave it.
    pub process: Option<u32>,
    pub hears: Hears,
    pub tells: Tells,
}

pub struct Hears(Lines<BufReader<Shared>>);
pub struct Tells(Arc<Stream>);

/// The same stream, read from here while it is written to from there.
struct Shared(Arc<Stream>);

impl AsyncRead for Shared {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut &*self.0).poll_read(context, into)
    }
}

/// Where the brain hears of someone new. Only the one holding the claim opens it.
pub fn open(home: &Home) -> Result<Listener> {
    Ok(ListenerOptions::new().name(home.door()?).create_tokio()?)
}

/// The next one to come.
pub async fn accept(door: &Listener) -> Result<Line> {
    Ok(Line::over(door.accept().await?))
}

impl Line {
    pub async fn to(home: &Home) -> Result<Self> {
        Ok(Self::over(Stream::connect(home.door()?).await?))
    }

    fn over(stream: Stream) -> Self {
        let process = stream.peer_creds().ok().and_then(|other| other.pid());
        let stream = Arc::new(stream);
        Self {
            process,
            hears: Hears(BufReader::new(Shared(stream.clone())).lines()),
            tells: Tells(stream),
        }
    }
}

impl Hears {
    /// None when the other side has gone. Nothing is lost when this is dropped halfway.
    pub async fn next<T: DeserializeOwned>(&mut self) -> Result<Option<T>> {
        let line = self.0.next_line().await?;
        Ok(line.map(|line| serde_json::from_str(&line)).transpose()?)
    }
}

impl Tells {
    pub async fn say(&mut self, what: &impl Serialize) -> Result<()> {
        let mut line = serde_json::to_vec(what)?;
        line.push(b'\n');
        Ok((&*self.0).write_all(&line).await?)
    }
}
