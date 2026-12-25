//! The user's own music: what is in a folder or a list, and what a song says of itself.

use std::cmp::Ordering;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use shared::Song;
use shared::see::Track;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{StandardTag, StandardVisualKey};

use super::net::is_address;

const MUSIC: &[&str] = &[
    "mp3", "flac", "m4a", "m4b", "mp4", "aac", "ogg", "oga", "wav", "mka", "mp2",
];
const LISTS: &[&str] = &["m3u", "m3u8", "pls"];
/// Deeper than anyone's folders, and an end for one that leads back into itself.
const DEEP: usize = 12;
/// Beside the music, for a song that has no picture in it.
const PICTURES: &[&str] = &["cover", "folder", "front", "album"];

/// Files, folders, lists and links, as songs. What each says of itself comes later.
pub fn all(from: &[String]) -> Vec<Track> {
    let mut found = Vec::new();
    for from in from {
        let from = from.trim().trim_matches('"');
        if is_address(from) {
            found.push(link(from));
        } else if !from.is_empty() {
            walk(Path::new(from), DEEP, &mut found);
        }
    }
    found
}

fn walk(at: &Path, deep: usize, found: &mut Vec<Track>) {
    if at.is_dir() {
        let Some(deep) = deep.checked_sub(1) else {
            return;
        };
        let inside = fs::read_dir(at).into_iter().flatten().flatten();
        let mut inside: Vec<PathBuf> = inside.map(|one| one.path()).collect();
        inside.sort_by(|a, b| by_name(a, b));
        for one in inside {
            // A list beside the songs that are in it would bring each of them twice.
            if !has(&one, LISTS) {
                walk(&one, deep, found);
            }
        }
    } else if has(at, MUSIC) && at.is_file() {
        found.push(file(at));
    } else if has(at, LISTS) {
        let list = fs::read(at).unwrap_or_default();
        for line in listed(&String::from_utf8_lossy(&list)) {
            if is_address(&line) {
                found.push(link(&line));
            } else if let Some(one) = at.parent().map(|folder| folder.join(&line))
                && has(&one, MUSIC)
                && one.is_file()
            {
                found.push(file(&one));
            }
        }
    }
}

/// What is in a list, one after the other. Both ways of writing one.
pub fn listed(list: &str) -> Vec<String> {
    let line = |line: &str| {
        let line = line.trim_start_matches('\u{feff}').trim();
        let named = line.split_once('=');
        let from = match named {
            Some((name, from)) if is_numbered(name) => from.trim(),
            _ if line.starts_with(['#', '[']) => return None,
            // The other lines of the second way.
            Some((name, _)) if !name.contains([':', '/', '\\', '.']) => return None,
            _ => line,
        };
        (!from.is_empty()).then(|| from.to_owned())
    };
    list.lines().filter_map(line).collect()
}

fn is_numbered(name: &str) -> bool {
    let name = name.trim().to_lowercase();
    let number = name.strip_prefix("file");
    number.is_some_and(|number| number.parse::<u32>().is_ok())
}

fn has(file: &Path, ends: &[&str]) -> bool {
    let end = file
        .extension()
        .map(|end| end.to_string_lossy().to_lowercase());
    end.is_some_and(|end| ends.contains(&end.as_str()))
}

/// 2 comes before 10.
fn by_name(a: &Path, b: &Path) -> Ordering {
    let parts = |path: &Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut parts: Vec<(u64, String)> = vec![(0, String::new())];
        for letter in name.to_lowercase().chars() {
            let last = parts.len() - 1;
            match letter.to_digit(10) {
                Some(digit) if parts[last].1.is_empty() && last > 0 => {
                    parts[last].0 = parts[last].0.saturating_mul(10) + u64::from(digit);
                }
                Some(digit) => parts.push((u64::from(digit), String::new())),
                None => parts[last].1.push(letter),
            }
        }
        parts
    };
    // Folders come after the songs beside them.
    (a.is_dir(), parts(a)).cmp(&(b.is_dir(), parts(b)))
}

fn link(address: &str) -> Track {
    let path = address.split(['?', '#']).next().unwrap_or(address);
    let end = path.trim_end_matches('/').rsplit('/').next();
    named(address, end.unwrap_or(address))
}

fn file(path: &Path) -> Track {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    named(&full.to_string_lossy(), &name)
}

fn named(from: &str, title: &str) -> Track {
    Track {
        from: from.into(),
        song: Song {
            title: title.into(),
            by: String::new(),
        },
        album: None,
        cover: None,
        length: None,
    }
}

/// With what the file says of itself. As it was when it says nothing.
pub fn read(track: &Track, covers: &Path) -> Option<Track> {
    let path = Path::new(&track.from);
    let mut hint = Hint::new();
    if let Some(end) = path.extension().and_then(|end| end.to_str()) {
        hint.with_extension(end);
    }
    let file = fs::File::open(path).ok()?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(&hint, stream, Default::default(), Default::default())
        .ok()?;
    let mut read = track.clone();
    read.length = length(format.as_ref()).or(read.length);
    let mut metadata = format.metadata();
    let said = metadata.skip_to_latest();
    let said = said.map(|said| &said.media);
    for tag in said.iter().flat_map(|said| &said.tags) {
        let not_empty = |said: &str| Some(said.trim().to_owned()).filter(|said| !said.is_empty());
        match &tag.std {
            Some(StandardTag::TrackTitle(title)) => {
                read.song.title = not_empty(title).unwrap_or(read.song.title);
            }
            Some(StandardTag::Artist(by)) => {
                read.song.by = not_empty(by).unwrap_or(read.song.by);
            }
            Some(StandardTag::Album(album)) => read.album = not_empty(album).or(read.album),
            _ => {}
        }
    }
    let mut pictures = said.iter().flat_map(|said| &said.visuals);
    let front = Some(StandardVisualKey::FrontCover);
    let picture = pictures
        .clone()
        .find(|picture| picture.usage == front)
        .or_else(|| pictures.next());
    let inside = picture.and_then(|picture| keep(&picture.data, covers));
    read.cover = inside.or_else(|| beside(path));
    Some(read)
}

pub fn length(format: &dyn FormatReader) -> Option<f64> {
    let track = format.default_track(TrackType::Audio)?;
    let long = track.time_base?.calc_duration(track.duration?)?;
    Some(long.as_secs_f64()).filter(|long| *long > 0.0)
}

/// One file for each picture, however many songs have it.
fn keep(picture: &[u8], covers: &Path) -> Option<String> {
    let end = match picture {
        [0xff, 0xd8, ..] => "jpg",
        [0x89, b'P', b'N', b'G', ..] => "png",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "webp",
        _ => return None,
    };
    let mut hasher = DefaultHasher::new();
    picture.hash(&mut hasher);
    let file = covers.join(format!("{:016x}.{end}", hasher.finish()));
    if !file.exists() {
        fs::create_dir_all(covers).ok()?;
        let new = file.with_extension("new");
        fs::write(&new, picture).ok()?;
        fs::rename(&new, &file).ok()?;
    }
    Some(file.to_string_lossy().into())
}

fn beside(song: &Path) -> Option<String> {
    let folder = song.parent()?;
    let all = PICTURES
        .iter()
        .flat_map(|name| ["jpg", "jpeg", "png"].map(|end| folder.join(format!("{name}.{end}"))));
    let found = all.into_iter().find(|picture| picture.is_file())?;
    Some(found.to_string_lossy().into())
}

/// Those of songs that aren't on the list any more.
pub fn forget_covers<'a>(covers: &Path, tracks: impl Iterator<Item = &'a Track>) {
    let used: Vec<&str> = tracks.filter_map(|track| track.cover.as_deref()).collect();
    for file in fs::read_dir(covers).into_iter().flatten().flatten() {
        let file = file.path();
        if !used.iter().any(|used| Path::new(used) == file) {
            let _ = fs::remove_file(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::tests::wav;

    fn titles(tracks: &[Track]) -> Vec<&str> {
        tracks.iter().map(|one| one.song.title.as_str()).collect()
    }

    #[test]
    fn a_folder_gives_its_songs_in_order_and_nothing_else() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name);
        fs::create_dir(at("1 more")).unwrap();
        for name in ["10 c.mp3", "2 b.MP3", "a.flac", "notes.txt", "1 more/d.ogg"] {
            fs::write(at(name), "").unwrap();
        }
        fs::write(at("all.m3u"), "a.flac\n").unwrap();
        let folder = folder.path().to_string_lossy().into_owned();
        assert_eq!(titles(&all(&[folder])), ["2 b", "10 c", "a", "d"]);
    }

    #[test]
    fn both_kinds_of_list_are_read() {
        let m3u = "\u{feff}#EXTM3U\n#EXTINF:1,A = B\nD:\\Music\\a = b.mp3\n\nhttp://a/b?x=1\n";
        assert_eq!(listed(m3u), ["D:\\Music\\a = b.mp3", "http://a/b?x=1"]);
        let pls = "[playlist]\nNumberOfEntries=1\nFile1=http://a/b?x=1\nTitle1=One\nVersion=2\n";
        assert_eq!(listed(pls), ["http://a/b?x=1"]);
    }

    #[test]
    fn a_list_on_this_pc_can_name_files_beside_it_and_links() {
        let folder = tempfile::tempdir().unwrap();
        let list = folder.path().join("mine.m3u8");
        fs::write(folder.path().join("a.mp3"), "").unwrap();
        fs::write(&list, "a.mp3\ngone.mp3\nhttps://b.example/live/\n").unwrap();
        let found = all(&[list.to_string_lossy().into()]);
        assert_eq!(titles(&found), ["a", "live"]);
        assert!(Path::new(&found[0].from).is_absolute());
    }

    #[test]
    fn a_song_says_how_long_it_is_and_has_the_picture_beside_it() {
        let folder = tempfile::tempdir().unwrap();
        let song = folder.path().join("one.wav");
        fs::write(&song, wav(&[0; 16_000], 8_000)).unwrap();
        fs::write(folder.path().join("cover.png"), "").unwrap();
        let track = file(&song);
        let track = read(&track, folder.path()).unwrap();
        assert_eq!(track.song.title, "one");
        assert!((track.length.unwrap() - 1.0).abs() < 0.01);
        assert!(track.cover.unwrap().ends_with("cover.png"));
    }

    #[test]
    fn a_picture_is_kept_once_and_goes_with_its_last_song() {
        let covers = tempfile::tempdir().unwrap();
        let picture = [0xff, 0xd8, 1, 2];
        let one = keep(&picture, covers.path()).unwrap();
        assert_eq!(keep(&picture, covers.path()).unwrap(), one);
        assert_eq!(keep(b"what", covers.path()), None);
        let track = Track {
            cover: Some(one.clone()),
            ..named("a", "a")
        };
        forget_covers(covers.path(), [&track].into_iter());
        assert!(Path::new(&one).exists());
        forget_covers(covers.path(), [].into_iter());
        assert!(!Path::new(&one).exists());
    }
}
