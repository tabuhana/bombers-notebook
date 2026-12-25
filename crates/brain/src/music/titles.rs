//! Stations send the title of a song in between the music.

pub struct Titles {
    every: Option<usize>,
    /// How much music there is until the next title.
    until: usize,
    /// How long the title is that is being read, once that is known.
    long: Option<usize>,
    title: Vec<u8>,
}

impl Titles {
    pub fn new(every: Option<usize>) -> Self {
        Self {
            every,
            until: every.unwrap_or_default(),
            long: None,
            title: Vec::new(),
        }
    }

    /// The music alone, and the last title that was in between.
    pub fn take(&mut self, chunk: &[u8]) -> (Vec<u8>, Option<String>) {
        let Some(every) = self.every else {
            return (chunk.to_vec(), None);
        };
        let (mut music, mut title) = (Vec::with_capacity(chunk.len()), None);
        let mut rest = chunk;
        while !rest.is_empty() {
            if self.until > 0 {
                let (now, then) = rest.split_at(self.until.min(rest.len()));
                music.extend_from_slice(now);
                self.until -= now.len();
                rest = then;
                continue;
            }
            let long = match self.long {
                Some(long) => long,
                None => {
                    let long = usize::from(rest[0]) * 16;
                    rest = &rest[1..];
                    *self.long.insert(long)
                }
            };
            let (now, then) = rest.split_at((long - self.title.len()).min(rest.len()));
            self.title.extend_from_slice(now);
            rest = then;
            if self.title.len() == long {
                title = read(&std::mem::take(&mut self.title)).or(title);
                (self.until, self.long) = (every, None);
            }
        }
        (music, title)
    }
}

fn read(said: &[u8]) -> Option<String> {
    let said = match std::str::from_utf8(said) {
        Ok(said) => said.to_owned(),
        // From before everyone wrote UTF-8.
        Err(_) => said.iter().map(|byte| char::from(*byte)).collect(),
    };
    let title = said.split_once("StreamTitle='")?.1;
    // A title can have a quote in it.
    let end = title.find("';").or_else(|| title.rfind('\''))?;
    Some(title[..end].trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn station(titles: &[&str]) -> Vec<u8> {
        let mut all = Vec::new();
        for title in titles {
            all.extend([7; 10]);
            let mut said = title.as_bytes().to_vec();
            said.resize(said.len().div_ceil(16) * 16, 0);
            all.push((said.len() / 16) as u8);
            all.extend(said);
        }
        all
    }

    #[test]
    fn titles_come_out_and_only_music_is_left_however_it_is_cut() {
        let all = station(&[
            "StreamTitle='Nujabes - Don't Go';StreamUrl='';",
            "",
            "StreamTitle='Two';",
        ]);
        for size in [1, 3, 16, 17, 1000] {
            let mut titles = Titles::new(Some(10));
            let (mut music, mut said) = (Vec::new(), Vec::new());
            for chunk in all.chunks(size) {
                let (now, title) = titles.take(chunk);
                music.extend(now);
                said.extend(title);
            }
            assert_eq!(music, [7; 30], "{size}");
            assert_eq!(said.last().unwrap(), "Two");
            if size < 1000 {
                assert_eq!(said, ["Nujabes - Don't Go", "Two"]);
            }
        }
    }

    #[test]
    fn without_titles_it_is_all_music() {
        assert_eq!(Titles::new(None).take(&[1, 2]), (vec![1, 2], None));
    }

    #[test]
    fn an_old_way_of_writing_is_read_too() {
        assert_eq!(read(b"StreamTitle='Beyonc\xe9';").unwrap(), "Beyonc\u{e9}");
    }
}
