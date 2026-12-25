//! Finding stations, in Radio Browser's list. It is made by its users and free for everyone.

use std::collections::BTreeSet;
use std::time::Duration;

use reqwest::{Client, Url};
use serde::Deserialize;
use shared::Song;
use shared::see::Track;
use tokio::time::timeout;

use super::net::{client, is_address};

/// Each has the whole list. The first one is whichever is best.
const HOSTS: [&str; 4] = ["all", "de1", "de2", "fi1"];
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);
const MOST: usize = 80;
const NO_ANSWER: &str = "The list of stations can't be reached right now";

type Trouble = String;

#[derive(Debug, Clone, Deserialize)]
struct Station {
    stationuuid: String,
    name: String,
    url: String,
    #[serde(default)]
    url_resolved: String,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    country: String,
    #[serde(default)]
    clickcount: u64,
}

/// By name, kind and country, the most listened to first.
pub async fn find(words: &str) -> Result<Vec<Track>, Trouble> {
    let client = client()?;
    let words = words.trim();
    if words.is_empty() {
        return Ok(tracks(ask(&client, &[]).await?));
    }
    let kind = words.to_lowercase();
    let (name, kind, place) = ([("name", words)], [("tag", &*kind)], [("country", words)]);
    let (named, kinds, places) = tokio::join!(
        ask(&client, &name),
        ask(&client, &kind),
        ask(&client, &place),
    );
    if let (Err(why), Err(_), Err(_)) = (&named, &kinds, &places) {
        return Err(why.clone());
    }
    let all = [named, kinds, places].into_iter().flatten().flatten();
    Ok(tracks(all.collect()))
}

async fn ask(client: &Client, by: &[(&str, &str)]) -> Result<Vec<Station>, Trouble> {
    let most = MOST.to_string();
    let how = [
        ("hidebroken", "true"),
        ("order", "clickcount"),
        ("reverse", "true"),
        ("limit", &most),
    ];
    for host in HOSTS {
        let address = format!("https://{host}.api.radio-browser.info/json/stations/search");
        let with = by.iter().chain(&how);
        let address = Url::parse_with_params(&address, with).map_err(|_| NO_ANSWER)?;
        let asked = async {
            let answer = client.get(address).send().await?.error_for_status()?;
            answer.json().await
        };
        if let Ok(Ok(found)) = timeout(ANSWERS_WITHIN, asked).await {
            return Ok(found);
        }
    }
    Err(NO_ANSWER.into())
}

fn tracks(mut found: Vec<Station>) -> Vec<Track> {
    found.sort_by_key(|station| std::cmp::Reverse(station.clickcount));
    let mut seen = BTreeSet::new();
    // The same one is often there more than once, under other names.
    found.retain(|station| {
        is_address(station.address())
            && seen.insert(station.stationuuid.clone())
            && seen.insert(station.address().to_owned())
    });
    found.truncate(MOST);
    found.iter().map(Station::track).collect()
}

impl Station {
    fn address(&self) -> &str {
        match self.url_resolved.trim() {
            "" => self.url.trim(),
            address => address,
        }
    }

    fn track(&self) -> Track {
        let kinds: Vec<&str> = self.tags.split(',').map(str::trim).collect();
        let kinds = kinds.into_iter().filter(|kind| !kind.is_empty()).take(3);
        let kinds = kinds.collect::<Vec<_>>().join(", ");
        Track {
            from: self.address().into(),
            song: Song {
                title: self.name.split_whitespace().collect::<Vec<_>>().join(" "),
                by: if kinds.is_empty() {
                    self.country.clone()
                } else {
                    kinds
                },
            },
            album: None,
            cover: None,
            length: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_station_is_there_once_with_the_most_listened_to_first() {
        let said = r#"[
            {"stationuuid": "a", "name": " Lofi\t 24/7 ", "url": "http://a/x.pls",
             "url_resolved": "http://a/x", "tags": "chillout,lofi,,study,sleep",
             "country": "Japan", "clickcount": 5, "hls": 0},
            {"stationuuid": "b", "name": "Two", "url": "http://b", "country": "Japan",
             "clickcount": 9},
            {"stationuuid": "c", "name": "One again", "url": "http://a/x", "clickcount": 1},
            {"stationuuid": "d", "name": "Bad", "url": "file:///c", "clickcount": 99}
        ]"#;
        let found = tracks(serde_json::from_str(said).unwrap());
        let read: Vec<_> = found
            .iter()
            .map(|one| {
                (
                    one.song.title.as_str(),
                    one.song.by.as_str(),
                    one.from.as_str(),
                )
            })
            .collect();
        assert_eq!(
            read,
            [
                ("Two", "Japan", "http://b"),
                ("Lofi 24/7", "chillout, lofi, study", "http://a/x"),
            ]
        );
    }
}
