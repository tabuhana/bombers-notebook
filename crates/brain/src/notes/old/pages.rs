//! The notes of the old Bombers, which are Markdown files in folders. Each becomes a page, and each
//! folder one that they are in.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::SystemTime;

use shared::parts::Stroke;

use super::parts::{Is, Over};
use crate::notes::book::part_of;
use crate::notes::set::Set;

pub const NOTES: &str = "notes";
/// For a page whose name is where a part keeps its things.
pub const APART: &str = "Notebook";
/// Deeper than this is a folder that leads back to itself.
const DEEPEST: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub path: Vec<String>,
    /// What was said about the note at its top.
    pub about: Set,
    pub blocks: Vec<String>,
    pub strokes: Vec<Stroke>,
    /// None is now.
    pub written: Option<SystemTime>,
}

pub fn all(folder: &Path, over: &mut Over) {
    look_in(folder, &mut Vec::new(), over);
}

fn look_in(folder: &Path, path: &mut Vec<String>, over: &mut Over) {
    let inside = match fs::read_dir(folder) {
        Ok(inside) => inside,
        Err(why) if why.kind() == ErrorKind::NotFound => return,
        Err(_) => return over.not("note folders", "it can't be opened"),
    };
    let mut inside: Vec<_> = inside.filter_map(Result::ok).collect();
    inside.sort_by_key(fs::DirEntry::file_name);
    for one in inside {
        let name = one.file_name().to_string_lossy().into_owned();
        // Such as what Obsidian keeps for itself.
        if name.starts_with('.') {
            continue;
        }
        let file = one.path();
        if file.is_dir() {
            if path.len() < DEEPEST {
                path.push(name);
                look_in(&file, path, over);
                path.pop();
            }
            continue;
        }
        let name = match name.rsplit_once('.') {
            Some((name, end)) if end.eq_ignore_ascii_case("md") && !name.trim().is_empty() => name,
            _ => {
                over.not("other files among the notes", "it isn't a note");
                continue;
            }
        };
        let Ok(text) = fs::read_to_string(&file) else {
            over.not(NOTES, "it can't be read");
            continue;
        };
        let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        let mut place = path.clone();
        place.push(name.to_owned());
        let mut keys = vec![format!("notebook/{}", place.join("/"))];
        let (about, id, body) = top(&text, name);
        keys.extend(id.map(|id| format!("notebook/{id}")));
        if part_of(&place).is_some() {
            place.insert(0, APART.into());
        }
        let page = Page {
            path: place,
            about,
            blocks: blocks(body),
            strokes: Vec::new(),
            written: one.metadata().and_then(|file| file.modified()).ok(),
        };
        over.puts(keys, NOTES, Is::Page(page));
    }
}

/// What is said at the top between two lines of `---`, its id, and all that comes after it. When a
/// line there can't be read, all of it stays in the text.
fn top<'a>(text: &'a str, name: &str) -> (Set, Option<String>, &'a str) {
    let nothing = (Set::default(), None, text);
    let Some((said, body)) = text.strip_prefix("---\n").and_then(split) else {
        return nothing;
    };
    let mut names: Vec<(String, Vec<String>)> = Vec::new();
    for line in said.lines().filter(|line| !line.trim().is_empty()) {
        let line = line.trim_end();
        if let Some(more) = line.trim_start().strip_prefix("- ") {
            let Some((_, values)) = names.last_mut() else {
                return nothing;
            };
            values.push(unquoted(more));
            continue;
        }
        let Some((name, value)) = line.split_once(':').filter(|(name, _)| is_name(name)) else {
            return nothing;
        };
        let value = value.trim();
        let list = value
            .strip_prefix('[')
            .and_then(|value| value.strip_suffix(']'));
        let values = match list {
            Some(list) => list.split(',').map(unquoted).collect(),
            None => vec![unquoted(value)],
        };
        names.push((name.into(), values));
    }
    let (mut about, mut id) = (Set::default(), None);
    for (is, values) in names {
        match is.as_str() {
            "id" => id = values.into_iter().next().filter(|id| !id.is_empty()),
            // Its page is already called that.
            "title" if values.first().is_some_and(|title| title == name) => {}
            // `date` is a word of Termina's own.
            "date" => about = about.put_all("written", values),
            _ => about = about.put_all(&is, values),
        }
    }
    (about, id, body)
}

fn split(text: &str) -> Option<(&str, &str)> {
    if let Some(body) = text.strip_prefix("---\n") {
        return Some(("", body));
    }
    let (said, body) = text.split_once("\n---")?;
    // Four of them would be something else.
    let body = match body.strip_prefix('\n') {
        Some(body) => body,
        None if body.is_empty() => body,
        None => return None,
    };
    Some((said, body))
}

fn is_name(name: &str) -> bool {
    let mut letters = name.chars();
    letters.next().is_some_and(char::is_alphabetic)
        && letters.all(|letter| letter.is_alphanumeric() || letter == '-' || letter == '_')
}

fn unquoted(value: &str) -> String {
    let value = value.trim();
    let inside = |quote: char| value.strip_prefix(quote)?.strip_suffix(quote);
    inside('"').or_else(|| inside('\'')).unwrap_or(value).into()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Item,
    Table,
    Quote,
    /// Until this many of this letter end it.
    Code(char, usize),
}

fn is_item(line: &str) -> bool {
    let line = line.trim_start();
    if ["- ", "* ", "+ "].iter().any(|sign| line.starts_with(sign)) {
        return true;
    }
    let rest = line.trim_start_matches(|letter: char| letter.is_ascii_digit());
    rest.len() < line.len() && (rest.starts_with(". ") || rest.starts_with(") "))
}

fn is_heading(line: &str) -> bool {
    let rest = line.trim_start_matches('#');
    (1..=6).contains(&(line.len() - rest.len())) && rest.starts_with(' ')
}

fn fence(line: &str) -> Option<(char, usize)> {
    let line = line.trim_start();
    let sign = line
        .chars()
        .next()
        .filter(|sign| ['`', '~'].contains(sign))?;
    let long = line.chars().take_while(|letter| *letter == sign).count();
    (long >= 3).then_some((sign, long))
}

/// A page is made of these, in order: a heading, a paragraph, a line of a list, a table, a quote
/// or some code. No line is lost but for the empty ones between them.
pub fn blocks(text: &str) -> Vec<String> {
    let mut blocks: Vec<(Kind, String)> = Vec::new();
    let mut open = false;
    for line in text.lines() {
        let last = blocks.last_mut().filter(|_| open);
        if let Some((Kind::Code(sign, long), code)) = last {
            code.push('\n');
            code.push_str(line);
            let is_end = fence(line).is_some_and(|(one, many)| one == *sign && many >= *long)
                && line.trim().chars().all(|letter| letter == *sign);
            open = !is_end;
            continue;
        }
        if line.trim().is_empty() {
            open = false;
            continue;
        }
        let kind = if let Some((sign, long)) = fence(line) {
            Kind::Code(sign, long)
        } else if is_item(line) {
            Kind::Item
        } else if line.trim_start().starts_with('|') {
            Kind::Table
        } else if line.trim_start().starts_with('>') {
            Kind::Quote
        } else {
            Kind::Text
        };
        let last = blocks.last_mut().filter(|_| open);
        match last {
            Some((before, block))
                if kind != Kind::Item
                    && !is_heading(line)
                    && (*before == kind || (*before == Kind::Item && kind == Kind::Text)) =>
            {
                block.push('\n');
                block.push_str(line);
            }
            _ => blocks.push((kind, line.into())),
        }
        // A heading is only its own line.
        open = !is_heading(line);
    }
    blocks.into_iter().map(|(_, block)| block).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "# Title\nright under it\nand on\n\n- one\n  more of one\n- [ ] two\n    - in two\n\n| a | b |\n|---|---|\n| 1 | 2 |\n> said\n> so\n\n```rust\nfn main() {\n\n    # not a heading\n}\n```\n1. first\n2) second\n#tag is text\n---\nlast";

    #[test]
    fn a_note_is_cut_where_its_pieces_end() {
        let right = [
            "# Title",
            "right under it\nand on",
            "- one\n  more of one",
            "- [ ] two",
            "    - in two",
            "| a | b |\n|---|---|\n| 1 | 2 |",
            "> said\n> so",
            "```rust\nfn main() {\n\n    # not a heading\n}\n```",
            "1. first",
            "2) second\n#tag is text\n---\nlast",
        ];
        assert_eq!(blocks(NOTE), right);
    }

    #[test]
    fn no_line_is_lost() {
        let lines = |text: &str| {
            let lines = text.lines().filter(|line| !line.trim().is_empty());
            lines.map(str::to_owned).collect::<Vec<_>>()
        };
        for note in [NOTE, "```\nnever closed\n\nstill in it", "", "\n\n", "one"] {
            assert_eq!(lines(&blocks(note).join("\n")), lines(note));
        }
    }

    #[test]
    fn what_is_said_at_the_top_becomes_names() {
        let note = "---\nid: 01ABC\ntitle: Tea\ntags: [green, \"hot drinks\"]\ndate: 2026-01-05\nsource:\n  - a: b\n  - c\n---\nThe text";
        let (about, id, body) = top(note, "Tea");
        assert_eq!((id.as_deref(), body), (Some("01ABC"), "The text"));
        assert_eq!(about.all("tags"), ["green", "hot drinks"]);
        assert_eq!(about.one("written"), Some("2026-01-05"));
        assert_eq!(about.all("source"), ["a: b", "c"]);
        assert_eq!(about.one("title"), None);
        assert_eq!(top(note, "Coffee").0.one("title"), Some("Tea"));
    }

    #[test]
    fn a_top_that_cant_be_read_stays_in_the_text() {
        for note in [
            "---\n{odd}\n---\ntext",
            "---\nid: 1\nnever closed",
            "--- \nid: 1\n---\n",
            "text",
        ] {
            let (about, id, body) = top(note, "a");
            assert!(about.is_empty() && id.is_none() && body == note, "{note}");
        }
        assert_eq!(top("---\n---\ntext", "a").2, "text");
    }
}
