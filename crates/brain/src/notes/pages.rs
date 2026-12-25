//! The notebook: a section of Termina is a page, and what hangs in it are its blocks, in order.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

use jiff::Timestamp;
use shared::parts::{
    self, Block, BlockIs, Kept, Line, LinkedFrom, Note, Page, PageLine, Pages, Stroke,
};
use termina_core::{Found, Id, Is, Order, Said, Section, Spot, Turn, Undated, handle};

use super::book::{Book, Trouble, Write, part_of};
use super::set::Set;

/// How a page looks, in a piece of its own.
const LOOK: &[&str] = &["icon", "picture"];
/// The first line of a drawing. Each line after it is a stroke, so what is added is only what
/// is new.
const DRAWING: &str = "bombers drawing 1";
const EMPTY: &str = "There is nothing in it yet";
const ONLY_PAGES: &str = "Only pages go at the top of the notebook";

struct Leaf {
    id: Id,
    name: String,
    /// The whole path of every section it hangs in. The top's is empty.
    places: Vec<Vec<String>>,
    linked: Vec<Id>,
}

/// Which page a link leads to.
struct Index {
    sections: Vec<Leaf>,
    by_path: HashMap<Vec<String>, Id>,
    by_name: HashMap<String, BTreeSet<Id>>,
}

fn key(path: &[String]) -> Vec<String> {
    path.iter().map(|name| handle(name)).collect()
}

fn whole(place: &[String], name: &str) -> Vec<String> {
    let mut path = place.to_vec();
    path.push(name.into());
    path
}

fn leaves(sections: Vec<Section>) -> Vec<Leaf> {
    let by_id: HashMap<Id, &Section> = sections.iter().map(|one| (one.id, one)).collect();
    let places = |section| places(section, &by_id, &mut Vec::new());
    let places: Vec<_> = sections.iter().map(places).collect();
    let leaf = |(section, places): (Section, _)| Leaf {
        id: section.id,
        name: section.name,
        places,
        linked: section.linked,
    };
    sections.into_iter().zip(places).map(leaf).collect()
}

/// `below` is what this was asked for, so that one that hangs in itself ends.
fn places(of: &Section, by_id: &HashMap<Id, &Section>, below: &mut Vec<Id>) -> Vec<Vec<String>> {
    if below.contains(&of.id) {
        return Vec::new();
    }
    below.push(of.id);
    let mut all = Vec::new();
    for above in &of.places {
        match above.map(|id| by_id.get(&id)) {
            None => all.push(Vec::new()),
            Some(None) => {}
            Some(Some(above)) => {
                let places = places(above, by_id, below).into_iter();
                all.extend(places.map(|place| whole(&place, &above.name)));
            }
        }
    }
    below.pop();
    all
}

impl Index {
    fn of(book: &Book) -> Result<Self, Trouble> {
        let sections = leaves(book.things.sections()?);
        let (mut by_path, mut by_name) = (HashMap::new(), HashMap::<_, BTreeSet<_>>::new());
        for section in &sections {
            for place in &section.places {
                by_path.insert(key(&whole(place, &section.name)), section.id);
            }
            let named = by_name.entry(handle(&section.name)).or_default();
            named.insert(section.id);
        }
        Ok(Self {
            sections,
            by_path,
            by_name,
        })
    }

    /// By the whole path, or by its name. Of several, the oldest.
    fn leads_to(&self, link: &str) -> Option<Id> {
        let path: Vec<String> = link.split('/').map(handle).collect();
        let by_path = self.by_path.get(&path).copied();
        by_path.or_else(|| self.by_name.get(&handle(link))?.first().copied())
    }

    /// The shortest that leads there.
    fn link_to(&self, id: Id) -> Option<String> {
        let section = self.sections.iter().find(|section| section.id == id)?;
        if self.leads_to(&section.name) == Some(id) && !section.name.contains('/') {
            return Some(section.name.clone());
        }
        let place = section.places.first()?;
        Some(whole(place, &section.name).join("/"))
    }
}

/// How a link to each is written. None when one of them is nowhere.
pub fn links_to(book: &Book, both: [Id; 2]) -> Result<Option<[String; 2]>, Trouble> {
    let index = Index::of(book)?;
    let [one, other] = both.map(|id| index.link_to(id));
    Ok(one.zip(other).map(Into::into))
}

/// Where the names in `[[Name]]`, `[[Name#heading]]` and `[[Name|as shown]]` are.
fn links(text: &str) -> Vec<Range<usize>> {
    let (mut found, mut from) = (Vec::new(), 0);
    while let Some(open) = text[from..].find("[[").map(|at| from + at + 2) {
        let Some(close) = text[open..].find("]]").map(|at| open + at) else {
            break;
        };
        // In `[[a [[b]]` the last one counts.
        let open = text[open..close]
            .rfind("[[")
            .map_or(open, |at| open + at + 2);
        let name = text[open..close]
            .find(['|', '#'])
            .map_or(close, |at| open + at);
        if !text[open..name].trim().is_empty() && !text[open..close].contains('\n') {
            found.push(open..name);
        }
        from = close + 2;
    }
    found
}

/// The first is the page's look, if it has one.
fn look_in(blocks: &[Found]) -> Option<(Id, Set)> {
    blocks.iter().find_map(|block| match &block.is {
        Is::Piece(said) => Some((block.id, Set::of(said))).filter(|(_, set)| set.has_only(LOOK)),
        _ => None,
    })
}

pub fn pages(book: &Book) -> Result<Pages, Trouble> {
    let index = Index::of(book)?;
    let mut icons: BTreeMap<Vec<String>, String> = BTreeMap::new();
    let mut leads: BTreeMap<Vec<String>, BTreeSet<Id>> = BTreeMap::new();
    let written = |at| book.day_of(at);
    let all = book
        .things
        .between(None, book.ever(), Undated::DayWritten(&written))?;
    for piece in all {
        let Is::Piece(said) = &piece.is else {
            continue;
        };
        let set = Set::of(said);
        let icon = set.one("icon").filter(|_| set.has_only(LOOK));
        let text = set.text.as_deref().unwrap_or_default();
        let to: Vec<Id> = links(text)
            .into_iter()
            .filter_map(|link| index.leads_to(&text[link]))
            .collect();
        for place in &piece.places {
            if let Some(icon) = icon {
                icons.insert(key(place), icon.into());
            }
            if !to.is_empty() {
                leads.entry(key(place)).or_default().extend(&to);
            }
        }
    }
    let mut pages = Vec::new();
    for section in &index.sections {
        for place in &section.places {
            let path = whole(place, &section.name);
            if !book.shows(&path) {
                continue;
            }
            let mut to = leads.get(&key(&path)).cloned().unwrap_or_default();
            to.extend(&section.linked);
            let seen = to
                .into_iter()
                .filter(|id| *id != section.id && is_seen(book, &index, *id));
            pages.push(PageLine {
                id: section.id.to_string(),
                icon: icons.get(&key(&path)).cloned(),
                part: part_of(&path).map(Into::into),
                leads_to: seen.map(|id| id.to_string()).collect(),
                path,
            });
        }
    }
    Ok(Pages { pages })
}

/// A page that is also in a locked part isn't.
fn is_seen(book: &Book, index: &Index, id: Id) -> bool {
    let section = index.sections.iter().find(|section| section.id == id);
    section.is_some_and(|section| {
        let mut places = section.places.iter();
        places.all(|place| book.shows(&whole(place, &section.name)))
    })
}

pub fn page(book: &Book, id: &str) -> Result<Option<Page>, Trouble> {
    let Ok(id) = id.parse::<Id>() else {
        return Ok(None);
    };
    let Some(Found {
        is: Is::Section(name),
        ..
    }) = book.things.look(id)?
    else {
        return Ok(None);
    };
    book.may(id)?;
    let index = Index::of(book)?;
    let place = book
        .things
        .places(id)?
        .into_iter()
        .next()
        .unwrap_or_default();
    let inside = book.things.under(Some(id), false)?;
    let look = look_in(&inside);
    let mut page = Page {
        id: id.to_string(),
        path: whole(&place, &name),
        icon: look.as_ref().and_then(|(_, look)| look.own("icon")),
        picture: look.as_ref().and_then(|(_, look)| look.own("picture")),
        ..Page::default()
    };
    for one in inside {
        let is = match one.is {
            Is::Piece(_) if look.as_ref().is_some_and(|(id, _)| *id == one.id) => continue,
            Is::Piece(Said::Text(text)) => BlockIs::Text(text),
            Is::Piece(Said::Details(names)) => BlockIs::Details(names),
            Is::Section(_) if !is_seen(book, &index, one.id) => continue,
            Is::Section(name) => {
                let inside = book.things.under(Some(one.id), false)?;
                let icon = look_in(&inside).and_then(|(_, look)| look.own("icon"));
                BlockIs::Page { name, icon }
            }
            Is::Drawing { .. } => {
                let bytes = book.things.drawing(one.id)?;
                page.strokes.extend(strokes(&bytes)?);
                continue;
            }
        };
        page.blocks.push(Block {
            id: one.id.to_string(),
            is,
        });
    }
    page.linked = linked(book, &index, id)?;
    Ok(Some(page))
}

fn linked(book: &Book, index: &Index, to: Id) -> Result<Vec<LinkedFrom>, Trouble> {
    let mut linked = Vec::new();
    for block in book.things.containing("[[")? {
        let Is::Piece(Said::Text(text)) = &block.is else {
            continue;
        };
        let mut links = links(text).into_iter();
        if !links.any(|link| index.leads_to(&text[link]) == Some(to)) {
            continue;
        }
        let places = book.things.places(block.id)?;
        if !places.iter().all(|place| book.shows(place)) {
            continue;
        }
        for path in places {
            let Some(page) = index.by_path.get(&key(&path)).filter(|page| **page != to) else {
                continue;
            };
            linked.push(LinkedFrom {
                page: page.to_string(),
                path,
                block: Some(block.id.to_string()),
                text: text.clone(),
            });
        }
    }
    let sections = index.sections.iter();
    let ties = sections.filter(|one| one.linked.contains(&to) && is_seen(book, index, one.id));
    linked.extend(ties.filter_map(|one| {
        Some(LinkedFrom {
            page: one.id.to_string(),
            path: whole(one.places.first()?, &one.name),
            block: None,
            text: String::new(),
        })
    }));
    Ok(linked)
}

/// How many are shown at most. Whoever wants more types more.
const FOUND: usize = 200;

pub fn found(book: &Book, words: &str) -> Result<Vec<Line>, Trouble> {
    if words.trim().is_empty() {
        return Ok(Vec::new());
    }
    let index = Index::of(book)?;
    let mut lines = Vec::new();
    for entry in book.things.search(words)? {
        let places = book.things.places(entry.thing)?;
        let Some(found) = book.things.look(entry.thing)? else {
            continue;
        };
        let (path, page, text) = match &found.is {
            Is::Section(name) => {
                let mut paths = places.iter().map(|place| whole(place, name));
                if !paths.clone().all(|path| book.shows(&path)) {
                    continue;
                }
                let path = paths.next().unwrap_or_default();
                (path, Some(found.id), name.clone())
            }
            Is::Piece(said) => {
                let set = Set::of(said);
                if set.has_only(LOOK) || !places.iter().all(|place| book.shows(place)) {
                    continue;
                }
                let path = places.into_iter().next().unwrap_or_default();
                let page = index.by_path.get(&key(&path)).copied();
                (path, page, set.line())
            }
            Is::Drawing { .. } => continue,
        };
        lines.push(Line {
            id: found.id.to_string(),
            page: page.map(|page| page.to_string()),
            path,
            day: found
                .date
                .or_else(|| Some(book.day_of(found.id.datetime()))),
            text,
        });
        if lines.len() == FOUND {
            break;
        }
    }
    Ok(lines)
}

pub fn change(write: &mut Write, turn: &mut Turn, note: &Note) -> Result<Option<Id>, Trouble> {
    match note {
        Note::NewPage { at, name } => {
            let name = name_of(name)?;
            let at = spot(write, turn, at)?;
            Ok(Some(turn.new_section(at, name)?))
        }
        Note::Rename { page, name } => {
            let (id, name) = (write.id(turn, page)?, name_of(name)?);
            write.may(turn, id)?;
            keep_links(write, turn, |turn| Ok((id, turn.rename(id, name)?)))?;
            Ok(None)
        }
        Note::Dress {
            page,
            icon,
            picture,
        } => {
            let id = write.id(turn, page)?;
            write.may(turn, id)?;
            let set = Set::default()
                .maybe("icon", icon.as_ref())
                .maybe("picture", picture.as_ref());
            let look = look_in(&turn.under(Some(id), false)?);
            match look {
                Some((look, _)) if set.is_empty() => turn.delete(look)?,
                Some((look, _)) => turn.say(look, &set.said())?,
                None if set.is_empty() => {}
                None => {
                    let first = Spot {
                        above: Some(id),
                        order: Order::First,
                    };
                    turn.add(first, &set.said(), None)?;
                }
            }
            Ok(None)
        }
        Note::Block { at, text } => {
            let at = spot(write, turn, at)?;
            if at.above.is_none() {
                return Err(ONLY_PAGES.into());
            }
            Ok(Some(turn.add(at, &text_of(text)?, None)?))
        }
        Note::Say { block, text } => {
            let id = write.id(turn, block)?;
            write.may(turn, id)?;
            match turn.look(id)?.map(|found| found.is) {
                Some(Is::Piece(Said::Text(_))) => turn.say(id, &text_of(text)?)?,
                Some(_) => return Err("That isn't a text".into()),
                None => return Err(super::book::GONE.into()),
            }
            Ok(None)
        }
        Note::Details { at, names } => {
            let at = spot(write, turn, at)?;
            if at.above.is_none() {
                return Err(ONLY_PAGES.into());
            }
            let said = details_of(names)?.ok_or(EMPTY)?;
            Ok(Some(turn.add(at, &said, None)?))
        }
        Note::SayDetails { block, names } => {
            let id = write.id(turn, block)?;
            write.may(turn, id)?;
            match turn.look(id)?.map(|found| found.is) {
                Some(Is::Piece(said @ Said::Details(_))) if !Set::of(&said).has_only(LOOK) => {}
                Some(_) => return Err("Those aren't details".into()),
                None => return Err(super::book::GONE.into()),
            }
            match details_of(names)? {
                Some(said) => turn.say(id, &said)?,
                None => turn.delete(id)?,
            }
            Ok(None)
        }
        Note::Move { id, from, to } => {
            let id = write.id(turn, id)?;
            write.may(turn, id)?;
            let from = from.as_ref().map(|from| write.id(turn, from)).transpose()?;
            let to = spot(write, turn, to)?;
            keep_links(write, turn, |turn| Ok((id, turn.place(id, from, to)?)))?;
            Ok(None)
        }
        Note::Draw { page, strokes } => {
            let id = write.id(turn, page)?;
            write.may(turn, id)?;
            draw(turn, id, &[], strokes)?;
            Ok(None)
        }
        Note::Undraw { page, strokes } => {
            let id = write.id(turn, page)?;
            write.may(turn, id)?;
            draw(turn, id, strokes, &[])?;
            Ok(None)
        }
    }
}

fn name_of(name: &str) -> Result<&str, Trouble> {
    let name = name.trim();
    // `[[a|b]]` would lead somewhere else.
    if name.is_empty() || name.contains(['[', ']', '|', '#', '\n']) {
        return Err("A page needs a name, without [ ] | or #".into());
    }
    Ok(name)
}

fn text_of(text: &str) -> Result<Said, Trouble> {
    if text.trim().is_empty() {
        return Err(EMPTY.into());
    }
    Ok(Said::Text(text.into()))
}

/// None when nothing is left. A name without anything goes, and so does an empty line.
fn details_of(names: &[(String, Vec<String>)]) -> Result<Option<Said>, Trouble> {
    let own = |values: &[String]| -> Vec<String> {
        let values = values.iter().map(|value| value.trim());
        let values = values.filter(|value| !value.is_empty());
        values.map(Into::into).collect()
    };
    let names = names
        .iter()
        .map(|(name, values)| (name.trim(), own(values)));
    let names: Vec<_> = names.filter(|(_, values)| !values.is_empty()).collect();
    for (name, _) in &names {
        let is_letter = |letter: char| letter.is_alphanumeric() || matches!(letter, '-' | '_');
        let is_word = name.starts_with(char::is_alphabetic) && name.chars().all(is_letter);
        let is_taken = |taken: &&str| name.eq_ignore_ascii_case(taken);
        if !is_word || LOOK.iter().chain(&["date"]).any(is_taken) {
            return Err("A detail needs a name of one word, and not date, icon or picture".into());
        }
    }
    let names = names.into_iter().map(|(name, all)| (name.into(), all));
    let names: Vec<_> = names.collect();
    Ok((!names.is_empty()).then_some(Said::Details(names)))
}

fn spot(write: &Write, turn: &Turn, at: &parts::Spot) -> Result<Spot, Trouble> {
    let above = at
        .page
        .as_ref()
        .map(|page| write.id(turn, page))
        .transpose()?;
    if let Some(page) = above {
        write.may(turn, page)?;
    }
    let order = match &at.order {
        parts::Order::First => Order::First,
        parts::Order::Last => Order::Last,
        parts::Order::Before(id) => Order::Before(write.id(turn, id)?),
        parts::Order::After(id) => Order::After(write.id(turn, id)?),
    };
    Ok(Spot { above, order })
}

/// Every link leads to the same page after it as before.
fn keep_links(
    write: &Write,
    turn: &mut Turn,
    work: impl FnOnce(&mut Turn) -> Result<(Id, Id), Trouble>,
) -> Result<(), Trouble> {
    let texts = |turn: &Turn| -> Result<Vec<(Id, String)>, Trouble> {
        let found = turn.containing("[[")?.into_iter();
        Ok(found
            .filter_map(|found| match found.is {
                Is::Piece(Said::Text(text)) => Some((found.id, text)),
                _ => None,
            })
            .collect())
    };
    let before = Index::of(&write.book(turn))?;
    let all = texts(turn)?;
    // It joined another of its name when the two differ.
    let (old, new) = work(turn)?;
    let after = Index::of(&write.book(turn))?;
    for (id, text) in all {
        let (mut changed, mut is_new) = (text.clone(), false);
        // From the last, so that the places of the others stay right.
        for link in links(&text).into_iter().rev() {
            let Some(to) = before.leads_to(&text[link.clone()]) else {
                continue;
            };
            let to = if to == old { new } else { to };
            if after.leads_to(&text[link.clone()]) != Some(to)
                && let Some(name) = after.link_to(to)
            {
                changed.replace_range(link, &name);
                is_new = true;
            }
        }
        if is_new {
            turn.say(id, &Said::Text(changed))?;
        }
    }
    Ok(())
}

fn lines(bytes: &[u8]) -> Result<Vec<&str>, Trouble> {
    let text = std::str::from_utf8(bytes).unwrap_or_default();
    let mut lines = text.lines();
    if lines.next() != Some(DRAWING) {
        return Err("This drawing was made with a newer Bombers".into());
    }
    Ok(lines.collect())
}

pub fn strokes(bytes: &[u8]) -> Result<Vec<Kept<Stroke>>, Trouble> {
    let lines = lines(bytes)?.into_iter();
    Ok(lines
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect())
}

/// Steps finer than anybody sees would only make it longer.
fn stroke_line(id: String, stroke: &Stroke) -> Option<String> {
    let mut stroke = stroke.clone();
    for point in stroke.points.chunks_mut(3) {
        for (n, one) in point.iter_mut().enumerate() {
            let fine = if n == 2 { 100.0 } else { 10.0 };
            *one = (*one * fine).round() / fine;
        }
    }
    serde_json::to_string(&Kept { id, is: stroke }).ok()
}

pub fn draw(turn: &mut Turn, page: Id, gone: &[String], new: &[Stroke]) -> Result<(), Trouble> {
    let inside = turn.under(Some(page), false)?.into_iter();
    let mut drawings = inside.filter(|one| matches!(one.is, Is::Drawing { .. }));
    let first = drawings.next().map(|one| one.id);
    // Two PCs can each have begun one. From now on it is one.
    let others: Vec<Id> = drawings.map(|one| one.id).collect();
    let mut all = vec![DRAWING.to_owned()];
    for id in first.iter().chain(&others) {
        let bytes = turn.drawing(*id)?;
        let kept = lines(&bytes)?.into_iter();
        // One that can't be read stays: it isn't ours to throw away.
        let kept = kept.filter(|line| {
            let stroke = serde_json::from_str::<Kept<Stroke>>(line);
            !stroke.is_ok_and(|stroke| gone.contains(&stroke.id))
        });
        all.extend(kept.map(Into::into));
    }
    // Never the same again, also when the last one was taken away.
    let now = Timestamp::now().as_microsecond();
    let new = new.iter().enumerate();
    all.extend(new.filter_map(|(n, stroke)| stroke_line(format!("{now:x}-{n}"), stroke)));
    let bytes = all.join("\n") + "\n";
    match first {
        Some(id) if all.len() == 1 => turn.delete(id)?,
        Some(id) => turn.redraw(id, bytes.as_bytes())?,
        None if all.len() == 1 => {}
        None => {
            let last = Spot {
                above: Some(page),
                order: Order::Last,
            };
            turn.add_drawing(last, bytes.as_bytes())?;
        }
    }
    for id in others {
        turn.delete(id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use shared::Colour;
    use shared::parts::Pen;

    use super::*;

    #[test]
    fn the_names_in_links_are_found_and_nothing_else() {
        let names = |text: &str| -> Vec<String> {
            links(text)
                .into_iter()
                .map(|link| text[link].into())
                .collect()
        };
        assert_eq!(
            names("See [[Gift ideas]] and [[A/B#c|there]]."),
            ["Gift ideas", "A/B"]
        );
        assert_eq!(names("[[a [[b]] [[]] [[ü]]"), ["b", "ü"]);
        assert!(names("[[open [one](x) ]").is_empty());
        assert!(names("[[a\nb]]").is_empty());
    }

    #[test]
    fn a_stroke_is_the_same_after_it_was_kept_and_only_as_fine_as_it_is_seen() {
        let stroke = Stroke {
            pen: Pen::Marker,
            colour: Some(Colour(0xff_0000)),
            cover: 0.5,
            width: 4.0,
            on: None,
            points: vec![1.234, 5.678, 0.456],
        };
        let line = stroke_line("a".into(), &stroke).unwrap();
        let bytes = format!("{DRAWING}\n{line}\nnonsense\n");
        let read = strokes(bytes.as_bytes()).unwrap();
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].id, "a");
        assert_eq!(read[0].is.points, [1.2, 5.7, 0.46]);
        assert!(strokes(b"bombers drawing 2\n").is_err());
    }
}
