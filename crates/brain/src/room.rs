//! Everyone who is talking to the brain, and what it does for them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use shared::{
    Ask, By, Chosen, Do, Home, Key, Look, SAME, SPEAKS, State, Tell, Theme, Thing, Wrong,
};
use tokio::sync::mpsc::UnboundedSender;

use crate::list::list;
use crate::settings::{self, Kind, Settings};
use crate::themes;

pub enum News {
    Came(u64, UnboundedSender<Tell>),
    Said(u64, Ask),
    Left(u64),
    /// Something in the themes folder changed.
    Themes,
}

pub struct Room {
    folder: PathBuf,
    settings: Settings,
    themes: Vec<Theme>,
    theme_troubles: Vec<String>,
    who: BTreeMap<u64, Who>,
    /// The look last used is the one that does what is typed.
    in_use: Option<u64>,
    /// What a look was told to do, and who is waiting to hear of it, with their number.
    waiting: BTreeMap<u64, (u64, u64)>,
    next: u64,
    /// Said once what changed is saved.
    done: Vec<(u64, u64, Option<String>)>,
    changed: bool,
    themes_changed: bool,
    is_off: bool,
}

struct Who {
    tell: UnboundedSender<Tell>,
    look: Option<Look>,
}

type Trouble = Option<String>;

impl Room {
    pub fn open(home: &Home) -> Result<Self> {
        let folder = home.folder.join("themes");
        let (themes, theme_troubles) = themes::all(&folder);
        Ok(Self {
            settings: Settings::open(&home.folder)?,
            folder,
            themes,
            theme_troubles,
            who: BTreeMap::new(),
            in_use: None,
            waiting: BTreeMap::new(),
            next: 0,
            done: Vec::new(),
            changed: false,
            themes_changed: false,
            is_off: false,
        })
    }

    pub fn themes_folder(&self) -> &Path {
        &self.folder
    }

    pub fn is_empty(&self) -> bool {
        self.who.is_empty()
    }

    pub fn is_off(&self) -> bool {
        self.is_off
    }

    pub fn hear(&mut self, news: News) {
        match news {
            News::Came(id, tell) => {
                self.who.insert(id, Who { tell, look: None });
            }
            News::Said(id, ask) => {
                self.answer(id, ask);
                if self.who.get(&id).is_some_and(|who| who.look.is_some()) {
                    self.in_use = Some(id);
                }
            }
            News::Left(id) => self.leave(id),
            News::Themes => self.themes_changed = true,
        }
    }

    /// Saves and tells everyone once, however much was said since the last time.
    pub fn settle(&mut self) {
        let mut unsaved = None;
        if std::mem::take(&mut self.themes_changed) {
            self.read_themes_again();
        }
        if self.changed {
            match self.settings.save() {
                Ok(()) => self.changed = false,
                Err(why) => {
                    unsaved = Some(format!("It is changed, but couldn't be saved: {why:#}"))
                }
            }
            let chosen = self.chosen();
            self.tell_all(|_| Tell::Chosen(chosen.clone()));
        }
        for (id, n, trouble) in std::mem::take(&mut self.done) {
            let trouble = trouble.or_else(|| unsaved.clone());
            self.tell(id, Tell::Done { n, trouble });
        }
    }

    fn answer(&mut self, id: u64, ask: Ask) {
        let (n, trouble) = match ask {
            Ask::Hello { speaks, look } => return self.greet(id, speaks, look),
            Ask::Done { n, trouble } => {
                if let Some((asker, n)) = self.waiting.remove(&n) {
                    self.done.push((asker, n, trouble));
                }
                return;
            }
            Ask::Do { n, what } => match self.does(id, n, &what) {
                Some(trouble) => (n, trouble),
                None => return,
            },
            Ask::Key { n, what, key } => (n, self.give_key(id, &what, key.as_ref())),
            Ask::Bring { n, bring } => {
                let left = self.settings.bring(&bring);
                self.changed = true;
                let trouble = format!("This couldn't be brought over: {}", left.join(", "));
                (n, (!left.is_empty()).then_some(trouble))
            }
            Ask::Off { n } => {
                let is_open = self.who.values().any(|who| who.look.is_some());
                self.is_off = !is_open;
                let trouble = "Bombers' window is open. Close it first";
                (n, is_open.then(|| trouble.to_owned()))
            }
        };
        self.done.push((id, n, trouble));
    }

    fn greet(&mut self, id: u64, speaks: u32, look: Option<Look>) {
        if speaks != SPEAKS {
            let why = "This and Bombers aren't the same version. Close both and start again";
            self.tell(id, Tell::Refused(why.into()));
            return;
        }
        let is_look = look.is_some();
        if let Some(who) = self.who.get_mut(&id) {
            who.look = look;
        }
        if is_look {
            self.in_use = Some(id);
        }
        let state = State {
            list: self.list(id),
            chosen: self.chosen(),
            themes: self.themes.clone(),
        };
        self.tell(id, Tell::State(state));
    }

    fn leave(&mut self, id: u64) {
        self.who.remove(&id);
        if self.in_use == Some(id) {
            let mut looks = self.who.iter().filter(|(_, who)| who.look.is_some());
            self.in_use = looks.next_back().map(|(id, _)| *id);
        }
        let left = self
            .waiting
            .extract_if(.., |_, (asker, _)| *asker == id || self.in_use.is_none());
        let why = "The window closed before it was done";
        let told = left.map(|(_, (asker, n))| (asker, n, Some(why.to_owned())));
        self.done.extend(told.filter(|(asker, ..)| *asker != id));
    }

    /// None when a look does it, and answers later.
    fn does(&mut self, id: u64, n: u64, what: &Do) -> Option<Trouble> {
        let mut list = self.list(id);
        let mut named = what.clone().named(&list);
        if let Err(Wrong::NoChoice(_)) = named.check(&list)
            && self.read_themes_again()
        {
            list = self.list(id);
            named = what.clone().named(&list);
        }
        let what = &named;
        let thing = match what.check(&list) {
            Ok(thing) => thing,
            Err(why) => return Some(Some(why.to_string())),
        };
        match thing.by {
            By::Look => self.pass_on(id, n, what),
            By::Bombers => {
                self.choose(what);
                Some(None)
            }
        }
    }

    fn pass_on(&mut self, id: u64, n: u64, what: &Do) -> Option<Trouble> {
        let Some(look) = self.in_use else {
            return Some(Some("Bombers' window isn't open".into()));
        };
        self.next += 1;
        self.waiting.insert(self.next, (id, n));
        let (n, what) = (self.next, what.clone());
        self.tell(look, Tell::Do { n, what });
        None
    }

    fn choose(&mut self, what: &Do) {
        let setting = settings::ALL.iter().find(|setting| setting.id == what.id);
        let (Some(setting), Some(with)) = (setting, what.with.as_deref()) else {
            return;
        };
        match (&setting.kind, what.for_app.as_deref()) {
            (Kind::Theme, Some(app)) => {
                self.settings
                    .choose_for(app, (with != SAME).then_some(with));
            }
            (Kind::Theme, None) => {
                if let Some(theme) = self.themes.iter().find(|theme| theme.id == with) {
                    self.settings.wear(theme);
                }
            }
            _ => self.settings.choose(setting, &setting.value(with)),
        }
        self.changed = true;
    }

    fn give_key(&mut self, id: u64, what: &Do, key: Option<&Key>) -> Trouble {
        let list = self.list(id);
        let what = &what.clone().named(&list);
        match what.check(&list) {
            // The key then asks which one.
            Ok(_) | Err(Wrong::Unfinished(_)) => {}
            Err(why) => return Some(why.to_string()),
        }
        if let Some(key) = key
            && let Some(has) = self.chosen().keys.get(key).filter(|has| *has != what)
        {
            return Some(format!("{} is already the key for {has}", key.shown()));
        }
        self.settings.give_key(what, key);
        self.changed = true;
        None
    }

    // One may have been put in the folder since.
    fn read_themes_again(&mut self) -> bool {
        let (themes, troubles) = themes::all(&self.folder);
        if themes == self.themes && troubles == self.theme_troubles {
            return false;
        }
        (self.themes, self.theme_troubles) = (themes, troubles);
        let themes = self.themes.clone();
        self.tell_all(|_| Tell::Themes(themes.clone()));
        let lists: BTreeMap<u64, Vec<Thing>> =
            self.who.keys().map(|id| (*id, self.list(*id))).collect();
        self.tell_all(|id| Tell::List(lists[&id].clone()));
        // The one that is chosen may have gone, or come back.
        let chosen = self.chosen();
        self.tell_all(|_| Tell::Chosen(chosen.clone()));
        true
    }

    // What is typed is about the look in use.
    fn list(&self, id: u64) -> Vec<Thing> {
        let look = |id: &u64| self.who.get(id)?.look.as_ref();
        let look = look(&id).or_else(|| look(self.in_use.as_ref()?));
        list(&self.themes, look)
    }

    fn chosen(&self) -> Chosen {
        self.settings.chosen(&self.themes, &self.theme_troubles)
    }

    // Whoever can't be told is about to leave.
    fn tell(&self, id: u64, tell: Tell) {
        if let Some(who) = self.who.get(&id) {
            let _ = who.tell.send(tell);
        }
    }

    fn tell_all(&self, tell: impl Fn(u64) -> Tell) {
        for id in self.who.keys() {
            self.tell(*id, tell(*id));
        }
    }
}
