//! Stations that come in small pieces, with a list of them that keeps changing.

use std::time::Duration;

use reqwest::Client;
use tokio::sync::mpsc::Sender;
use tokio::time::{sleep, timeout};

use super::net::beside;
use super::ts;

const ANSWERS_WITHIN: Duration = Duration::from_secs(15);
/// How far from the end a station begins, so that the next piece is always there in time.
const BEHIND: usize = 3;
/// A list that says nothing new for so many looks in a row has gone.
const LOOKS: u32 = 20;
const NO_ANSWER: &str = "It can't be reached right now";
const NOT_YET: &str = "This station's kind of stream can't be played";

type Trouble = String;

pub struct First {
    address: String,
    list: List,
    music: Vec<u8>,
    /// The number of the piece after this one.
    next: u64,
}

#[derive(Debug, Default, PartialEq)]
struct List {
    /// Other lists with the same music, and how much each sends in a second.
    others: Vec<(u64, bool, String)>,
    first: u64,
    pieces: Vec<String>,
    /// What comes before the first piece, for some kinds.
    before: Option<String>,
    /// In seconds.
    each: u64,
    is_whole: bool,
    is_secret: bool,
}

pub async fn first(client: &Client, address: &str) -> Result<(First, String), Trouble> {
    let mut address = address.to_owned();
    let mut list = look(client, &address).await?;
    if let Some(best) = best(&list.others) {
        address = beside(&address, best).ok_or(NOT_YET)?;
        list = look(client, &address).await?;
    }
    if list.is_secret || !list.others.is_empty() {
        return Err(NOT_YET.into());
    }
    let from = match list.is_whole {
        true => 0,
        false => list.pieces.len().saturating_sub(BEHIND),
    };
    let piece = list.pieces.get(from).ok_or(NO_ANSWER)?;
    let piece = get(client, &address, piece).await.ok_or(NO_ANSWER)?;
    let (mut music, mut kind) = take(piece).ok_or(NOT_YET)?;
    if let Some(before) = &list.before {
        let before = get(client, &address, before).await.ok_or(NO_ANSWER)?;
        music.splice(..0, before);
        kind = "audio/mp4";
    }
    let next = list.first + from as u64 + 1;
    let first = First {
        address,
        list,
        music,
        next,
    };
    Ok((first, kind.into()))
}

/// Until nobody listens, or it has ended.
pub async fn follow(client: &Client, first: First, to: &Sender<Vec<u8>>) {
    let First {
        address,
        mut list,
        music,
        mut next,
    } = first;
    if to.send(music).await.is_err() {
        return;
    }
    let mut looks = 0;
    loop {
        // So far behind that some are gone already, it goes on with what there is. A number
        // that is lower than before is a station that began anew.
        let end = list.first + list.pieces.len() as u64;
        if next < list.first || next > end + BEHIND as u64 {
            next = list.first;
        }
        let new = list.pieces.iter().skip((next - list.first) as usize);
        for piece in new {
            next += 1;
            looks = 0;
            if let Some((music, _)) = get(client, &address, piece).await.and_then(take)
                && to.send(music).await.is_err()
            {
                return;
            }
        }
        looks += 1;
        if list.is_whole || looks > LOOKS {
            return;
        }
        sleep(Duration::from_secs(list.each.clamp(2, 12)) / 2).await;
        if let Ok(new) = look(client, &address).await {
            list = new;
        }
    }
}

async fn look(client: &Client, address: &str) -> Result<List, Trouble> {
    let list = get(client, address, "").await.ok_or(NO_ANSWER)?;
    Ok(read(&String::from_utf8_lossy(&list)))
}

async fn get(client: &Client, address: &str, piece: &str) -> Option<Vec<u8>> {
    let address = match piece {
        "" => address.to_owned(),
        piece => beside(address, piece)?,
    };
    let get = async {
        let answer = client.get(address).send().await?.error_for_status()?;
        answer.bytes().await
    };
    let answer = timeout(ANSWERS_WITHIN, get).await.ok()?.ok()?;
    Some(answer.to_vec())
}

fn read(said: &str) -> List {
    let mut list = List {
        each: 6,
        ..List::default()
    };
    let mut other = None;
    for line in said.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (tag, value) = line.split_once(':').unwrap_or((line, ""));
        match tag {
            "#EXT-X-STREAM-INF" => {
                let much = part(value, "BANDWIDTH").and_then(|much| much.parse().ok());
                other = Some((much.unwrap_or(0), part(value, "RESOLUTION").is_some()));
            }
            "#EXT-X-MEDIA-SEQUENCE" => list.first = value.parse().unwrap_or(0),
            "#EXT-X-TARGETDURATION" => list.each = value.parse().unwrap_or(6),
            "#EXT-X-MAP" => list.before = part(value, "URI"),
            "#EXT-X-KEY" => list.is_secret |= part(value, "METHOD").is_none_or(|by| by != "NONE"),
            "#EXT-X-ENDLIST" => list.is_whole = true,
            _ if line.starts_with('#') => {}
            _ => match other.take() {
                Some((much, has_picture)) => list.others.push((much, has_picture, line.into())),
                None => list.pieces.push(line.into()),
            },
        }
    }
    list
}

/// `NAME=value` or `NAME="value"` among others, where a value can have a comma in it.
fn part(value: &str, name: &str) -> Option<String> {
    let mut rest = value;
    while let Some((this, after)) = rest.split_once('=') {
        let (said, next) = match after.strip_prefix('"') {
            Some(after) => after.split_once('"')?,
            None => after.split_at(after.find(',').unwrap_or(after.len())),
        };
        if this.trim_matches([',', ' ']) == name {
            return Some(said.into());
        }
        rest = next;
    }
    None
}

/// The best sound, and never a picture that nobody sees if there is one without.
fn best(others: &[(u64, bool, String)]) -> Option<&str> {
    let sound = others.iter().filter(|(_, has_picture, _)| !has_picture);
    let best = sound.max_by_key(|(much, ..)| *much);
    let best = best.or_else(|| others.iter().min_by_key(|(much, ..)| *much));
    best.map(|(.., address)| address.as_str())
}

/// The music in a piece, and its kind.
fn take(piece: Vec<u8>) -> Option<(Vec<u8>, &'static str)> {
    if ts::is(&piece) {
        return ts::music(&piece);
    }
    if piece.get(4..8).is_some_and(|kind| {
        [b"styp", b"moof", b"sidx", b"ftyp", b"emsg"]
            .iter()
            .any(|is| kind == *is)
    }) {
        return Some((piece, "audio/mp4"));
    }
    let from = after_id3(&piece);
    let kind = match piece.get(from..from + 2)? {
        [0xff, second] if second & 0xf6 == 0xf0 => "audio/aac",
        [0xff, second] if second & 0xe0 == 0xe0 => "audio/mpeg",
        _ => return None,
    };
    Some((piece[from..].to_vec(), kind))
}

fn after_id3(piece: &[u8]) -> usize {
    match piece {
        [b'I', b'D', b'3', _, _, _, a, b, c, d, ..] => {
            let long = [a, b, c, d].into_iter();
            10 + long.fold(0, |long, byte| (long << 7) | usize::from(byte & 0x7f))
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_read() {
        let list = read(
            "#EXTM3U\n#EXT-X-TARGETDURATION:8\n#EXT-X-MEDIA-SEQUENCE:41\n\
             #EXTINF:8,\na.ts\n#EXTINF:8,\nb.ts?x=1:2\n",
        );
        assert_eq!((list.first, list.each), (41, 8));
        assert_eq!(list.pieces, ["a.ts", "b.ts?x=1:2"]);
        assert!(!list.is_whole && !list.is_secret && list.others.is_empty());
        let secret = "#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\na.ts\n#EXT-X-ENDLIST\n";
        let list = read(secret);
        assert!(list.is_secret && list.is_whole);
        assert!(!read("#EXT-X-KEY:METHOD=NONE\n").is_secret);
    }

    #[test]
    fn the_best_sound_is_picked_from_many() {
        let list = read(
            "#EXT-X-STREAM-INF:CODECS=\"mp4a.40.2,x\",BANDWIDTH=64000\nlow.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=128000\nhigh.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=1x1\nfilm.m3u8\n",
        );
        assert_eq!(best(&list.others), Some("high.m3u8"));
        assert!(list.pieces.is_empty());
        assert_eq!(best(&list.others[2..]), Some("film.m3u8"));
        assert_eq!(best(&[]), None);
    }

    #[test]
    fn a_piece_says_what_it_is_and_loses_what_is_no_music() {
        let mut piece = b"ID3\x04\0\0\0\0\0\x02xx".to_vec();
        piece.extend([0xff, 0xf1, 1]);
        assert_eq!(take(piece), Some((vec![0xff, 0xf1, 1], "audio/aac")));
        assert_eq!(take(vec![0xff, 0xfb, 1]).unwrap().1, "audio/mpeg");
        assert_eq!(take(b"\0\0\0\x08moof".to_vec()).unwrap().1, "audio/mp4");
        assert_eq!(take(b"<html>".to_vec()), None);
    }
}
