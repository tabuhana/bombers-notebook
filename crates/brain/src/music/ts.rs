//! The way television packs its sound, which many stations use too.

const LONG: usize = 188;
const SYNC: u8 = 0x47;

#[derive(Default)]
struct Found {
    /// Where the table with what there is comes in.
    table: Option<u16>,
    music: Option<(u16, &'static str)>,
}

pub fn is(piece: &[u8]) -> bool {
    piece.first() == Some(&SYNC) && piece.get(LONG).is_none_or(|next| *next == SYNC)
}

/// The first music in it, and its kind.
pub fn music(piece: &[u8]) -> Option<(Vec<u8>, &'static str)> {
    let mut found = Found::default();
    let mut music = Vec::new();
    for packet in piece.chunks_exact(LONG) {
        if packet[0] != SYNC {
            return None;
        }
        let begins = packet[1] & 0x40 != 0;
        let of = u16::from_be_bytes([packet[1] & 0x1f, packet[2]]);
        let from = match packet[3] & 0x30 {
            0x10 => 4,
            // Something else comes first, and says how long it is.
            0x30 => 5 + usize::from(packet[4]),
            _ => continue,
        };
        let Some(rest) = packet.get(from..) else {
            continue;
        };
        if of == 0 && begins {
            found.table = table(rest).and_then(first_program).or(found.table);
        } else if Some(of) == found.table && begins {
            found.music = found.music.or_else(|| table(rest).and_then(first_music));
        } else if found.music.is_some_and(|(is, _)| is == of) {
            // Each part of the music begins with when it is to be heard.
            let head = match (begins, rest) {
                (true, [0, 0, 1, _, _, _, _, _, long, ..]) => 9 + usize::from(*long),
                _ => 0,
            };
            music.extend_from_slice(rest.get(head..).unwrap_or_default());
        }
    }
    let (_, kind) = found.music?;
    Some((music, kind))
}

/// What is in a table, without the check at its end.
fn table(rest: &[u8]) -> Option<&[u8]> {
    let from = 1 + usize::from(*rest.first()?);
    let table = rest.get(from..)?;
    let long = usize::from(u16::from_be_bytes([table.get(1)? & 0x0f, *table.get(2)?]));
    table.get(8..(3 + long).checked_sub(4)?)
}

fn first_program(table: &[u8]) -> Option<u16> {
    let mut all = table.chunks_exact(4);
    // The one with no number only tells where the names of the stations are.
    let program = all.find(|program| program[..2] != [0, 0])?;
    Some(u16::from_be_bytes([program[2] & 0x1f, program[3]]))
}

fn first_music(table: &[u8]) -> Option<(u16, &'static str)> {
    let long = |at: usize| {
        let long = [table.get(at)? & 0x0f, *table.get(at + 1)?];
        Some(usize::from(u16::from_be_bytes(long)))
    };
    let mut at = 4 + long(2)?;
    loop {
        let one = table.get(at..at + 5)?;
        let of = u16::from_be_bytes([one[1] & 0x1f, one[2]]);
        match one[0] {
            0x0f => return Some((of, "audio/aac")),
            0x03 | 0x04 => return Some((of, "audio/mpeg")),
            _ => at += 5 + long(at + 3)?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(of: u16, begins: bool, rest: &[u8]) -> Vec<u8> {
        let [high, low] = of.to_be_bytes();
        let mut packet = vec![SYNC, high | if begins { 0x40 } else { 0 }, low, 0x30];
        let fills = LONG - 5 - rest.len();
        packet.push(fills as u8);
        packet.extend(vec![0xff; fills]);
        packet.extend(rest);
        packet
    }

    fn told(table: &[u8]) -> Vec<u8> {
        let long = table.len() + 9;
        let mut all = vec![0, 0, 0xb0, long as u8, 0, 1, 0xc1, 0, 0];
        all.extend(table);
        all.extend([0; 4]);
        all
    }

    #[test]
    fn only_the_music_is_left() {
        let mut piece = packet(0, true, &told(&[0, 1, 0xe1, 0x00]));
        // A picture first, and then the sound.
        let has = [
            0xe1, 1, 0xf0, 0, 0x1b, 0xe1, 1, 0xf0, 0, 0x0f, 0xe1, 2, 0xf0, 0,
        ];
        piece.extend(packet(0x100, true, &told(&has)));
        piece.extend(packet(0x101, true, &[9; 20]));
        let head = [0, 0, 1, 0xc0, 0, 0, 0x80, 0x80, 2, 5, 5];
        piece.extend(packet(0x102, true, &[&head[..], &[1, 2, 3]].concat()));
        piece.extend(packet(0x102, false, &[4, 5]));
        assert!(is(&piece));
        assert_eq!(music(&piece), Some((vec![1, 2, 3, 4, 5], "audio/aac")));
    }

    #[test]
    fn what_is_broken_is_no_music() {
        assert_eq!(music(&[SYNC; LONG]), None);
        assert!(!is(b"ID3"));
    }
}
