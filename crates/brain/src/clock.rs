//! Timers, Pomodoro and what rings. All of it is an end and never a count, so a PC that slept
//! is right again at once.

use std::path::PathBuf;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use shared::Home;
use shared::parts::{
    CLOCK, Clock as Seen, Focus, Kept, Notice, Place, Reminder, Runs, Timer, Timing,
};

use crate::notes::times;

/// A long break comes after so many.
const TILL_LONG: u32 = 4;
const LONGEST: u64 = 60 * 60 * 24 * 7;
const GONE: &str = "That timer isn't there any more";

/// In seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lengths {
    pub focus: u64,
    pub short: u64,
    pub long: u64,
}

pub struct Clock {
    file: PathBuf,
    kept: Known,
    /// None until the notes were read once, or what was missed would be lost.
    reminders: Option<Vec<Kept<Reminder>>>,
    places: Vec<Kept<Place>>,
    pub lengths: Lengths,
    is_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    timers: Vec<Timer>,
    rang: Option<Timer>,
    focus: Option<Focus>,
    /// Every reminder up to then has rung.
    rung: Timestamp,
    count: u64,
}

impl Default for Known {
    fn default() -> Self {
        Self {
            timers: Vec::new(),
            rang: None,
            focus: None,
            rung: Timestamp::now(),
            count: 0,
        }
    }
}

fn after(now: Timestamp, seconds: u64) -> Timestamp {
    let long = SignedDuration::from_secs(seconds.min(LONGEST) as i64);
    now.saturating_add(long).unwrap_or(now)
}

fn left(runs: Runs, now: Timestamp) -> u64 {
    match runs {
        Runs::Left(seconds) => seconds,
        Runs::Until(end) => {
            let left = end.duration_since(now).as_secs_f64().ceil();
            left.max(0.0) as u64
        }
    }
}

fn pause(runs: &mut Runs, now: Timestamp) {
    *runs = Runs::Left(left(*runs, now));
}

fn resume(runs: &mut Runs, now: Timestamp) {
    if let Runs::Left(seconds) = *runs {
        *runs = Runs::Until(after(now, seconds));
    }
}

fn end(runs: Runs) -> Option<Timestamp> {
    match runs {
        Runs::Until(end) => Some(end),
        Runs::Left(_) => None,
    }
}

impl Clock {
    pub fn new(home: &Home, lengths: Lengths) -> Self {
        let file = home.folder.join("clock.json");
        let kept = std::fs::read_to_string(&file).ok();
        let kept: Option<Known> = kept.and_then(|kept| serde_json::from_str(&kept).ok());
        let mut kept = kept.unwrap_or_default();
        // A PC whose clock was wrong once would never ring again.
        kept.rung = kept.rung.min(Timestamp::now());
        Self {
            file,
            kept,
            reminders: None,
            places: Vec::new(),
            lengths,
            is_changed: true,
        }
    }

    pub fn times(&mut self, reminders: Vec<Kept<Reminder>>, places: Vec<Kept<Place>>) {
        (self.reminders, self.places) = (Some(reminders), places);
        self.is_changed = true;
    }

    /// Whether it changed since this was asked.
    pub fn changed(&mut self) -> bool {
        std::mem::take(&mut self.is_changed)
    }

    pub fn seen(&self) -> Seen {
        Seen {
            timers: self.kept.timers.clone(),
            rang: self.kept.rang.clone(),
            focus: self.kept.focus.clone(),
            reminders: self.reminders.clone().unwrap_or_default(),
            places: self.places.clone(),
        }
    }

    /// Something runs that would be lost with Bombers.
    pub fn is_running(&self) -> bool {
        let timers = self.kept.timers.iter().map(|timer| timer.runs);
        let focus = self.kept.focus.iter().map(|focus| focus.runs);
        timers.chain(focus).any(|runs| end(runs).is_some())
    }

    pub fn next(&self, now: Timestamp) -> Option<Timestamp> {
        let timers = self.kept.timers.iter().map(|timer| timer.runs);
        let focus = self.kept.focus.iter().map(|focus| focus.runs);
        let ends = timers.chain(focus).filter_map(end);
        let reminders = self.reminders.as_deref().unwrap_or_default();
        // What came between is still due.
        let rings = times::next(reminders, self.kept.rung.min(now), &TimeZone::system());
        ends.chain(rings).min()
    }

    /// All that has to ring by now.
    pub fn due(&mut self, now: Timestamp) -> Vec<Notice> {
        let notice = |text: String, at| Notice {
            section: CLOCK.into(),
            text,
            at,
        };
        let mut due = Vec::new();
        let mut rang: Option<(Timestamp, Timer)> = None;
        self.kept.timers.retain(|timer| {
            let Some(end) = end(timer.runs).filter(|end| *end <= now) else {
                return true;
            };
            let name = if timer.name.is_empty() {
                "The timer"
            } else {
                &timer.name
            };
            due.push(notice(format!("{name} is done"), end));
            if rang.as_ref().is_none_or(|(last, _)| *last <= end) {
                rang = Some((end, timer.clone()));
            }
            false
        });
        if let Some((_, timer)) = rang {
            self.kept.rang = Some(timer);
        }
        let ended = self.kept.focus.as_ref().and_then(|focus| end(focus.runs));
        if let Some(end) = ended.filter(|end| *end <= now) {
            due.push(notice(self.next_stretch(now), end));
        }
        if let Some(reminders) = &self.reminders {
            let rang = times::rang(reminders, self.kept.rung, now, &TimeZone::system());
            due.extend(rang.into_iter().map(|(at, name)| notice(name, at)));
            self.kept.rung = now;
        }
        if !due.is_empty() {
            due.sort_by_key(|notice| notice.at);
            self.change();
        }
        due
    }

    /// A break begins by itself, and work when the user does.
    fn next_stretch(&mut self, now: Timestamp) -> String {
        let lengths = self.lengths;
        let Some(focus) = &mut self.kept.focus else {
            return String::new();
        };
        focus.is_break = !focus.is_break;
        if focus.is_break {
            focus.done += 1;
            let is_long = focus.done % TILL_LONG == 0;
            focus.long = if is_long { lengths.long } else { lengths.short };
            focus.runs = Runs::Until(after(now, focus.long));
            if is_long {
                "Time for a long break"
            } else {
                "Time for a break"
            }
            .into()
        } else {
            focus.long = lengths.focus;
            focus.runs = Runs::Left(focus.long);
            "The break is over".into()
        }
    }

    pub fn does(&mut self, to: Timing, now: Timestamp) -> Option<String> {
        match to {
            Timing::Timer { name, seconds } => {
                if !(1..=LONGEST).contains(&seconds) {
                    return Some("A timer is a second to a week long".into());
                }
                self.kept.count += 1;
                self.kept.rang = None;
                self.kept.timers.push(Timer {
                    id: self.kept.count.to_string(),
                    name: name.trim().into(),
                    long: seconds,
                    runs: Runs::Until(after(now, seconds)),
                });
            }
            Timing::Pause { id } => match self.timer(&id) {
                Some(timer) => pause(&mut timer.runs, now),
                None => return Some(GONE.into()),
            },
            Timing::Resume { id } => match self.timer(&id) {
                Some(timer) => resume(&mut timer.runs, now),
                None => return Some(GONE.into()),
            },
            Timing::Stop { id } => {
                let rang = self.kept.rang.take_if(|timer| timer.id == id);
                if rang.is_none() && self.timer(&id).is_none() {
                    return Some(GONE.into());
                }
                self.kept.timers.retain(|timer| timer.id != id);
            }
            Timing::Focus => match &mut self.kept.focus {
                Some(focus) => resume(&mut focus.runs, now),
                None => {
                    self.kept.focus = Some(Focus {
                        is_break: false,
                        done: 0,
                        long: self.lengths.focus,
                        runs: Runs::Until(after(now, self.lengths.focus)),
                    });
                }
            },
            Timing::PauseFocus => match &mut self.kept.focus {
                Some(focus) => pause(&mut focus.runs, now),
                None => return Some("Pomodoro isn't on".into()),
            },
            Timing::SkipFocus => {
                if self.kept.focus.is_none() {
                    return Some("Pomodoro isn't on".into());
                }
                let was_break = self.kept.focus.as_ref().is_some_and(|focus| focus.is_break);
                self.next_stretch(now);
                if let Some(focus) = self.kept.focus.as_mut() {
                    // Whoever skips the break wants to work, and what was skipped isn't done.
                    if was_break {
                        resume(&mut focus.runs, now);
                    } else {
                        focus.done -= 1;
                    }
                }
            }
            Timing::StopFocus => self.kept.focus = None,
        }
        self.change();
        None
    }

    /// One key for both.
    pub fn focus_or_pause(&mut self, now: Timestamp) -> Option<String> {
        let runs = self.kept.focus.as_ref().and_then(|focus| end(focus.runs));
        self.does(
            if runs.is_some() {
                Timing::PauseFocus
            } else {
                Timing::Focus
            },
            now,
        )
    }

    fn timer(&mut self, id: &str) -> Option<&mut Timer> {
        self.kept.timers.iter_mut().find(|timer| timer.id == id)
    }

    fn change(&mut self) {
        self.is_changed = true;
        self.save();
    }

    // Not saved, a timer is only gone after Bombers was quit.
    fn save(&self) {
        if let Ok(kept) = serde_json::to_string(&self.kept) {
            let new = self.file.with_extension("new");
            let _ = std::fs::write(&new, kept).and_then(|()| std::fs::rename(&new, &self.file));
        }
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTHS: Lengths = Lengths {
        focus: 1500,
        short: 300,
        long: 900,
    };

    fn clock() -> (Clock, tempfile::TempDir, Timestamp) {
        let folder = tempfile::tempdir().unwrap();
        let home = Home::new(folder.path().into()).unwrap();
        (Clock::new(&home, LENGTHS), folder, Timestamp::now())
    }

    #[test]
    fn a_timer_rings_once_and_stands_still_while_it_is_paused() {
        let (mut clock, folder, now) = clock();
        let tea = Timing::Timer {
            name: "Tea".into(),
            seconds: 180,
        };
        assert_eq!(clock.does(tea, now), None);
        assert_eq!(clock.next(now), Some(after(now, 180)));
        assert_eq!(
            clock.does(Timing::Pause { id: "1".into() }, after(now, 60)),
            None
        );
        assert!(!clock.is_running() && clock.due(after(now, 900)).is_empty());
        assert_eq!(
            clock.does(Timing::Resume { id: "1".into() }, after(now, 900)),
            None
        );
        drop(clock);
        // Also when Bombers was off when it ended.
        let home = Home::new(folder.path().into()).unwrap();
        let mut clock = Clock::new(&home, LENGTHS);
        let due = clock.due(after(now, 5000));
        assert_eq!((due.len(), due[0].text.as_str()), (1, "Tea is done"));
        assert_eq!(due[0].at, after(now, 1020));
        assert!(clock.due(after(now, 6000)).is_empty());
        // Whoever looks later still sees that it came, until it is put away.
        let rang = clock.seen().rang.unwrap();
        assert_eq!((rang.long, rang.runs), (180, Runs::Until(after(now, 1020))));
        assert_eq!(clock.does(Timing::Stop { id: "1".into() }, now), None);
        assert!(clock.seen().rang.is_none());
        assert!(clock.does(Timing::Stop { id: "1".into() }, now).is_some());
    }

    #[test]
    fn of_two_that_rang_the_later_one_is_there_until_another_is_started() {
        let (mut clock, _folder, now) = clock();
        let timer = |name: &str, seconds| Timing::Timer {
            name: name.into(),
            seconds,
        };
        clock.does(timer("Cake", 90), now);
        clock.does(timer("Tea", 60), now);
        assert_eq!(clock.due(after(now, 100)).len(), 2);
        assert_eq!(clock.seen().rang.unwrap().name, "Cake");
        clock.does(timer("Eggs", 60), now);
        assert!(clock.seen().rang.is_none());
    }

    #[test]
    fn every_fourth_break_is_long_and_work_waits_for_the_user() {
        let (mut clock, _folder, mut now) = clock();
        for round in 1..=4 {
            assert_eq!(clock.does(Timing::Focus, now), None);
            now = after(now, 1500);
            assert_eq!(clock.due(now).len(), 1);
            let focus = clock.seen().focus.unwrap();
            assert!(focus.is_break && focus.done == round);
            assert_eq!(focus.long, if round == 4 { 900 } else { 300 });
            now = after(now, focus.long);
            assert_eq!(clock.due(now).len(), 1);
            assert_eq!(clock.seen().focus.unwrap().runs, Runs::Left(1500));
        }
        assert!(!clock.is_running());
    }

    #[test]
    fn what_is_skipped_isnt_done() {
        let (mut clock, _folder, now) = clock();
        assert!(clock.does(Timing::SkipFocus, now).is_some());
        clock.does(Timing::Focus, now);
        clock.does(Timing::SkipFocus, now);
        let focus = clock.seen().focus.unwrap();
        assert!(focus.is_break && focus.done == 0);
        clock.does(Timing::SkipFocus, now);
        assert!(!clock.seen().focus.unwrap().is_break && clock.is_running());
    }
}
