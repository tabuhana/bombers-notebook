//! Music from the internet: a file, or a station that never ends.

use std::io::{self, Read, Seek, SeekFrom};
use std::time::Duration;

use reqwest::header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_TYPE, HeaderMap, RANGE};
use reqwest::{Client, Response, StatusCode, Url};
use symphonia::core::io::MediaSource;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};
use tokio::time::{sleep, timeout};

use super::{files, hls, titles::Titles};

/// Some stations send a web page to a browser, so it says that it isn't one.
const WHO: &str = "music-player";
const ANSWERS_WITHIN: Duration = Duration::from_secs(12);
/// A station that says nothing for that long has gone.
const QUIET_FOR: Duration = Duration::from_secs(20);
/// Between one try and the next. The last one is for all that come after.
const AGAIN: [u64; 4] = [1, 3, 10, 30];
/// About a megabyte.
const AHEAD: usize = 64;
/// A playlist can name another one.
const DEEP: usize = 4;

const NO_ANSWER: &str = "It can't be reached right now";
const NO_MUSIC: &str = "There is no music at that address";

/// In plain words.
type Trouble = String;

/// What a song that is being played hears of its address.
pub enum Said {
    Title(String),
    /// It is gone, and is tried again.
    Lost,
    Back,
}

#[derive(Clone)]
pub struct Net {
    pub runtime: Handle,
    /// Everything ends once the other half of it is dropped.
    pub stop: watch::Receiver<()>,
}

/// For a song to be read from, on a thread of its own.
pub struct Remote {
    net: Net,
    client: Client,
    address: String,
    pub kind: String,
    /// None for a station.
    length: Option<u64>,
    can_seek: bool,
    at: u64,
    chunks: mpsc::Receiver<Vec<u8>>,
    rest: Vec<u8>,
    rest_at: usize,
}

pub fn client() -> Result<Client, Trouble> {
    let client = Client::builder()
        .user_agent(WHO)
        .connect_timeout(ANSWERS_WITHIN);
    client.build().map_err(|_| NO_ANSWER.into())
}

pub fn is_address(from: &str) -> bool {
    let start = from.get(..8).unwrap_or(from).to_lowercase();
    start.starts_with("http://") || start == "https://"
}

impl Remote {
    pub fn open(
        net: &Net,
        address: &str,
        say: impl Fn(Said) + Send + 'static,
    ) -> Result<Self, Trouble> {
        let client = client()?;
        let mut stop = net.stop.clone();
        let opening = async {
            tokio::select! {
                _ = stop.changed() => Err(NO_ANSWER.into()),
                found = find(&client, address) => found,
            }
        };
        let found = net.runtime.block_on(opening)?;
        let (tell, chunks) = mpsc::channel(AHEAD);
        let mut remote = Self {
            net: net.clone(),
            client: client.clone(),
            address: String::new(),
            kind: String::new(),
            length: None,
            can_seek: false,
            at: 0,
            chunks,
            rest: Vec::new(),
            rest_at: 0,
        };
        match found {
            Found::Pieces { address } => {
                let (first, kind) = net.runtime.block_on(hls::first(&client, &address))?;
                remote.kind = kind;
                remote.spawn(async move { hls::follow(&client, first, &tell).await });
            }
            Found::Answer { address, answer } => {
                remote.address = address.clone();
                remote.kind = answer.kind.clone();
                remote.length = answer.length;
                remote.can_seek = answer.length.is_some() && answer.can_seek;
                if answer.length.is_some() {
                    remote.spawn(fetch(client, address, *answer, 0, tell));
                } else {
                    remote.spawn(listen(client, address, *answer, tell, say));
                }
            }
        }
        Ok(remote)
    }

    pub fn is_live(&self) -> bool {
        self.length.is_none()
    }

    fn spawn(&self, does: impl Future<Output = ()> + Send + 'static) {
        let mut stop = self.net.stop.clone();
        self.net.runtime.spawn(async move {
            tokio::select! {
                _ = stop.changed() => {}
                () = does => {}
            }
        });
    }
}

impl Read for Remote {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        while self.rest_at == self.rest.len() {
            match self.chunks.blocking_recv() {
                Some(chunk) => (self.rest, self.rest_at) = (chunk, 0),
                None => return Ok(0),
            }
        }
        let rest = &self.rest[self.rest_at..];
        let read = rest.len().min(to.len());
        to[..read].copy_from_slice(&rest[..read]);
        self.rest_at += read;
        self.at += read as u64;
        Ok(read)
    }
}

impl Seek for Remote {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let length = self.length.filter(|_| self.can_seek);
        let length = length.ok_or_else(|| io::Error::other("it only goes forward"))?;
        let to = match to {
            SeekFrom::Start(to) => Some(to),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => length.checked_add_signed(by),
        };
        let to = to.ok_or_else(|| io::Error::other("before the beginning"))?;
        let to = to.min(length);
        let ahead = to.checked_sub(self.at).map(|by| by as usize);
        if let Some(by) = ahead.filter(|by| *by <= self.rest.len() - self.rest_at) {
            self.rest_at += by;
        } else {
            let (tell, chunks) = mpsc::channel(AHEAD);
            (self.chunks, self.rest, self.rest_at) = (chunks, Vec::new(), 0);
            let (client, address) = (self.client.clone(), self.address.clone());
            self.spawn(async move {
                if let Ok(answer) = ask(&client, &address, to).await {
                    fetch(client, address, answer, to, tell).await;
                }
            });
        }
        self.at = to;
        Ok(to)
    }
}

impl MediaSource for Remote {
    fn is_seekable(&self) -> bool {
        self.can_seek
    }

    fn byte_len(&self) -> Option<u64> {
        self.length
    }
}

/// What came back, before any of the music.
struct Answer {
    kind: String,
    length: Option<u64>,
    can_seek: bool,
    /// How much music there is between one title and the next.
    titles_every: Option<usize>,
    body: Body,
}

enum Body {
    Web(Response),
    Plain(TcpStream, Vec<u8>),
}

enum Found {
    Answer {
        address: String,
        answer: Box<Answer>,
    },
    /// It comes in pieces, with a list of them.
    Pieces { address: String },
}

impl Body {
    async fn next(&mut self) -> Option<Vec<u8>> {
        let next = async {
            match self {
                Self::Web(answer) => answer.chunk().await.ok()?.map(|chunk| chunk.to_vec()),
                Self::Plain(line, first) if first.is_empty() => {
                    let mut chunk = vec![0; 16 * 1024];
                    let read = line.read(&mut chunk).await.ok()?;
                    chunk.truncate(read);
                    (read > 0).then_some(chunk)
                }
                Self::Plain(_, first) => Some(std::mem::take(first)),
            }
        };
        timeout(QUIET_FOR, next).await.ok()?
    }
}

/// An address can be of a list with the real one in it.
async fn find(client: &Client, address: &str) -> Result<Found, Trouble> {
    let mut address = address.to_owned();
    for _ in 0..DEEP {
        let mut answer = ask(client, &address, 0).await?;
        if answer.kind.starts_with("text/html") {
            return Err(NO_MUSIC.into());
        }
        if !is_list(&answer.kind, &address) {
            let answer = Box::new(answer);
            return Ok(Found::Answer { address, answer });
        }
        let mut list = Vec::new();
        while let Some(chunk) = answer.body.next().await {
            list.extend(chunk);
            if list.len() > 256 * 1024 {
                return Err(NO_MUSIC.into());
            }
        }
        let list = String::from_utf8_lossy(&list);
        if list.contains("#EXT-X-") {
            return Ok(Found::Pieces { address });
        }
        let next = files::listed(&list).into_iter();
        let next = next.filter_map(|line| beside(&address, &line)).next();
        address = next.ok_or(NO_MUSIC)?;
    }
    Err(NO_MUSIC.into())
}

/// Only ever another address: a list from the internet names no files on this PC.
pub fn beside(address: &str, line: &str) -> Option<String> {
    let full = Url::parse(address).ok()?.join(line).ok()?;
    ["http", "https"]
        .contains(&full.scheme())
        .then(|| full.to_string())
}

fn is_list(kind: &str, address: &str) -> bool {
    let lists = ["mpegurl", "scpls", "pls+xml"];
    if lists.iter().any(|list| kind.contains(list)) {
        return true;
    }
    let path = address.split(['?', '#']).next().unwrap_or_default();
    let is_named = [".m3u", ".m3u8", ".pls"]
        .iter()
        .any(|end| path.to_lowercase().ends_with(end));
    is_named && !(kind.starts_with("audio/mp") || kind.starts_with("audio/aac"))
}

async fn ask(client: &Client, address: &str, from: u64) -> Result<Answer, Trouble> {
    let mut asked = client.get(address).header("Icy-MetaData", "1");
    if from > 0 {
        asked = asked.header(RANGE, format!("bytes={from}-"));
    }
    let answer = timeout(ANSWERS_WITHIN, asked.send()).await;
    let answer = match answer.map_err(|_| NO_ANSWER)? {
        Ok(answer) => answer,
        // Old stations don't answer the way the web does.
        Err(why) if !why.is_connect() && address.starts_with("http://") => {
            let plain = timeout(ANSWERS_WITHIN, ask_plainly(address)).await;
            return plain.ok().flatten().ok_or_else(|| NO_ANSWER.into());
        }
        Err(_) => return Err(NO_ANSWER.into()),
    };
    let status = answer.status();
    if !status.is_success() || (from > 0 && status != StatusCode::PARTIAL_CONTENT) {
        return Err(NO_ANSWER.into());
    }
    let headers = answer.headers();
    let titles_every = said(headers, "icy-metaint").and_then(|every| every.parse().ok());
    let is_station = headers.keys().any(|name| name.as_str().starts_with("icy-"));
    let length = said(headers, CONTENT_LENGTH.as_str()).and_then(|long| long.parse().ok());
    Ok(Answer {
        kind: said(headers, CONTENT_TYPE.as_str())
            .unwrap_or_default()
            .to_lowercase(),
        // Some say a very big number instead of none.
        length: length.filter(|_| !is_station),
        can_seek: said(headers, ACCEPT_RANGES.as_str()).is_some_and(|by| by == "bytes"),
        titles_every: titles_every.filter(|every| *every > 0),
        body: Body::Web(answer),
    })
}

fn said<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

async fn ask_plainly(address: &str) -> Option<Answer> {
    let address = Url::parse(address).ok()?;
    let host = address.host_str()?;
    let port = address.port_or_known_default()?;
    let mut line = TcpStream::connect((host.trim_matches(['[', ']']), port))
        .await
        .ok()?;
    let mut path = address.path().to_owned();
    if let Some(query) = address.query() {
        path = format!("{path}?{query}");
    }
    let asked = format!(
        "GET {path} HTTP/1.0\r\nHost: {host}:{port}\r\nUser-Agent: {WHO}\r\nIcy-MetaData: 1\r\n\r\n"
    );
    line.write_all(asked.as_bytes()).await.ok()?;
    let mut read = Vec::new();
    let end = loop {
        if let Some(end) = read.windows(4).position(|four| four == b"\r\n\r\n") {
            break end + 4;
        }
        if read.len() > 16 * 1024 || line.read_buf(&mut read).await.ok()? == 0 {
            return None;
        }
    };
    let first = read.split_off(end);
    let (kind, titles_every) = plain_answer(&String::from_utf8_lossy(&read))?;
    Some(Answer {
        kind,
        length: None,
        can_seek: false,
        titles_every,
        body: Body::Plain(line, first),
    })
}

fn plain_answer(head: &str) -> Option<(String, Option<usize>)> {
    let mut lines = head.lines();
    let mut first = lines.next()?.split_whitespace();
    first.next()?;
    if first.next()? != "200" {
        return None;
    }
    let (mut kind, mut every) = ("audio/mpeg".to_owned(), None);
    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        match name.to_lowercase().as_str() {
            "content-type" => kind = value.trim().to_lowercase(),
            "icy-metaint" => every = value.trim().parse().ok(),
            _ => {}
        }
    }
    Some((kind, every.filter(|every| *every > 0)))
}

/// The rest of a file. Broken off, it goes on from there.
async fn fetch(
    client: Client,
    address: String,
    mut answer: Answer,
    mut at: u64,
    to: mpsc::Sender<Vec<u8>>,
) {
    let end = answer.length.map(|length| at + length);
    let mut tries = AGAIN.iter();
    loop {
        while let Some(chunk) = answer.body.next().await {
            at += chunk.len() as u64;
            if to.send(chunk).await.is_err() {
                return;
            }
            tries = AGAIN.iter();
        }
        if end.is_none_or(|end| at >= end) {
            return;
        }
        answer = loop {
            let Some(wait) = tries.next() else { return };
            sleep(Duration::from_secs(*wait)).await;
            if let Ok(answer) = ask(&client, &address, at).await {
                break answer;
            }
        };
    }
}

/// A station, for as long as anyone listens. Gone, it is asked again until it is back.
async fn listen(
    client: Client,
    address: String,
    mut answer: Answer,
    to: mpsc::Sender<Vec<u8>>,
    say: impl Fn(Said),
) {
    let mut tries = 0;
    loop {
        let mut titles = Titles::new(answer.titles_every);
        while let Some(chunk) = answer.body.next().await {
            let (music, title) = titles.take(&chunk);
            if let Some(title) = title {
                say(Said::Title(title));
            }
            if to.send(music).await.is_err() {
                return;
            }
            if std::mem::take(&mut tries) > 0 {
                say(Said::Back);
            }
        }
        answer = loop {
            if tries == 1 {
                say(Said::Lost);
            }
            sleep(Duration::from_secs(AGAIN[tries.min(AGAIN.len() - 1)])).await;
            tries += 1;
            if let Ok(answer) = ask(&client, &address, 0).await {
                break answer;
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_from_the_internet_only_leads_to_the_internet() {
        let from = "http://radio.example/lists/one.m3u";
        let to = |line| beside(from, line);
        assert_eq!(
            to("live.mp3").unwrap(),
            "http://radio.example/lists/live.mp3"
        );
        assert_eq!(to("https://b.example/x").unwrap(), "https://b.example/x");
        assert_eq!(to("file:///C:/Users/secret.mp3"), None);
        assert_eq!(to("C:\\Users\\secret.mp3"), None);
    }

    #[test]
    fn a_list_is_known_by_its_kind_or_its_name() {
        assert!(is_list("application/vnd.apple.mpegurl", "http://a/b"));
        assert!(is_list("audio/x-scpls", "http://a/b"));
        assert!(is_list("text/plain", "http://a/b.PLS?x=1"));
        assert!(!is_list("audio/mpeg", "http://a/b"));
        assert!(!is_list("audio/mpeg", "http://a/b.m3u"));
    }

    #[test]
    fn an_old_station_is_understood() {
        let head = "ICY 200 OK\r\nicy-name: One\r\ncontent-type:Audio/AACP\r\nicy-metaint:8192\r\n";
        assert_eq!(plain_answer(head), Some(("audio/aacp".into(), Some(8192))));
        assert_eq!(plain_answer("ICY 401 Service Unavailable\r\n"), None);
    }

    #[test]
    fn addresses_are_told_from_files() {
        assert!(is_address("HTTPS://a.example"));
        assert!(is_address("http://a"));
        assert!(!is_address("C:\\Music\\http.mp3"));
        assert!(!is_address("ü"));
    }

    #[test]
    fn a_file_is_read_whole_goes_on_when_it_breaks_off_and_can_be_moved_in() {
        let music: Vec<u8> = (0..200_000_u32).map(|n| (n % 251) as u8).collect();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let door = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let address = format!("http://{}/one.mp3", door.local_addr().unwrap());
        let has = music.clone();
        runtime.spawn(async move {
            loop {
                let (mut line, _) = door.accept().await.unwrap();
                let mut asked = vec![0; 4096];
                let read = line.read(&mut asked).await.unwrap();
                let asked = String::from_utf8_lossy(&asked[..read]).to_lowercase();
                let from = asked.split("range: bytes=").nth(1);
                let from: usize =
                    from.map_or(0, |from| from.split('-').next().unwrap().parse().unwrap());
                let status = if from > 0 {
                    "206 Partial Content"
                } else {
                    "200 OK"
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: audio/mpeg\r\nAccept-Ranges: bytes\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n",
                    has.len() - from
                );
                line.write_all(head.as_bytes()).await.unwrap();
                // Never more than this at once, so it breaks off.
                let end = has.len().min(from + 90_000);
                let _ = line.write_all(&has[from..end]).await;
            }
        });
        let (_playing, stop) = watch::channel(());
        let net = Net {
            runtime: runtime.handle().clone(),
            stop,
        };
        let mut remote = Remote::open(&net, &address, |_| {}).unwrap();
        assert!(!remote.is_live() && remote.is_seekable());
        assert_eq!(remote.kind, "audio/mpeg");
        let mut all = Vec::new();
        remote.read_to_end(&mut all).unwrap();
        assert!(all == music);
        remote.seek(SeekFrom::Start(150_000)).unwrap();
        let mut end = Vec::new();
        remote.read_to_end(&mut end).unwrap();
        assert!(end == music[150_000..]);
    }
}
