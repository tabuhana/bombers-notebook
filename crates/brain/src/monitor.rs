//! How this PC is doing, once a second, for as long as somebody looks.

use std::collections::BTreeMap;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use anyhow::Result;
use shared::see::{Disk, Monitor, Processor, Program, Room};
use sysinfo::{Disks, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::cards::Cards;
use crate::network;

const EVERY: Duration = Duration::from_secs(1);
/// Looking at a disk can wake it.
const DISKS_EVERY: Duration = Duration::from_secs(30);
const MOST_PROGRAMS: usize = 30;

/// It stops when this is dropped.
pub struct Watch(#[expect(dead_code, reason = "hanging up is what ends it")] Sender<()>);

pub fn watch(say: impl Fn(Result<Monitor>) + Send + 'static) -> Watch {
    let (kept, ends) = channel();
    std::thread::spawn(move || {
        let mut numbers = match Numbers::open() {
            Ok(numbers) => numbers,
            Err(why) => return say(Err(why)),
        };
        // What is used is counted between two looks, so the first says nothing yet.
        let mut wait = sysinfo::MINIMUM_CPU_UPDATE_INTERVAL;
        while ends.recv_timeout(wait) == Err(RecvTimeoutError::Timeout) {
            say(Ok(numbers.look()));
            wait = EVERY;
        }
    });
    Watch(kept)
}

struct Numbers {
    system: System,
    disks: Disks,
    disks_at: Instant,
    cards: Cards,
    heat: Heat,
    network: network::Bytes,
    network_at: Instant,
}

impl Numbers {
    fn open() -> Result<Self> {
        let mut numbers = Self {
            system: System::new()?,
            disks: Disks::new_with_refreshed_list()?,
            disks_at: Instant::now(),
            cards: Cards::open(),
            heat: Heat::default(),
            network: network::bytes(),
            network_at: Instant::now(),
        };
        numbers.refresh();
        Ok(numbers)
    }

    fn refresh(&mut self) {
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        let what = ProcessRefreshKind::nothing().with_cpu().with_memory();
        self.system
            .refresh_processes_specifics(ProcessesToUpdate::All, true, what);
        self.cards.refresh();
        if self.disks_at.elapsed() >= DISKS_EVERY {
            self.disks.refresh(true);
            self.disks_at = Instant::now();
        }
    }

    fn look(&mut self) -> Monitor {
        self.refresh();
        let system = &self.system;
        let cores: Vec<f32> = system.cpus().iter().map(sysinfo::Cpu::cpu_usage).collect();
        let name = system.cpus().first().map_or("", |core| core.brand()).trim();
        let network = network::bytes();
        let took = self.network_at.elapsed().as_secs_f64();
        let (down, up) = network.since(self.network, took);
        (self.network, self.network_at) = (network, Instant::now());
        let running = system.processes().iter();
        // The first one is only what the processor has left.
        let running = running.filter(|(id, _)| **id != Pid::from_u32(0));
        let running = running.map(|(_, one)| {
            let name = one.name().to_string_lossy().into_owned();
            (name, one.cpu_usage(), one.memory())
        });
        Monitor {
            programs: programs(running, cores.len()),
            processor: Processor {
                name: name.into(),
                used: system.global_cpu_usage(),
                heat: self.heat.hear(self.cards.zone_heat()),
                cores,
            },
            memory: Room {
                used: system.used_memory(),
                all: system.total_memory(),
            },
            graphics: self.cards.look(),
            disks: self.disks.iter().map(disk).collect(),
            down,
            up,
            on_for: System::uptime().unwrap_or_default(),
        }
    }
}

fn disk(disk: &sysinfo::Disk) -> Disk {
    let all = disk.total_space();
    let place = disk.mount_point().to_string_lossy();
    Disk {
        name: place.trim_end_matches('\\').into(),
        room: Room {
            used: all.saturating_sub(disk.available_space()),
            all,
        },
    }
}

/// Together under one name, since one program can be dozens of them.
fn programs(running: impl Iterator<Item = (String, f32, u64)>, cores: usize) -> Vec<Program> {
    let mut programs: BTreeMap<String, Program> = BTreeMap::new();
    for (name, used, memory) in running {
        let short = name.strip_suffix(".exe").unwrap_or(&name);
        let program = programs.entry(short.to_lowercase()).or_default();
        if program.count == 0 {
            program.name = short.into();
        }
        program.count += 1;
        // Of one core, which is more than a hundred for one that uses several.
        program.used += used / cores.max(1) as f32;
        program.memory += memory;
    }
    let mut programs: Vec<Program> = programs.into_values().collect();
    programs.sort_by(|a, b| {
        let used = (b.used * 10.0).round().total_cmp(&(a.used * 10.0).round());
        used.then(b.memory.cmp(&a.memory))
    });
    programs.truncate(MOST_PROGRAMS);
    programs
}

/// Many PCs answer with one number that never moves, which is no temperature.
#[derive(Default)]
struct Heat {
    first: Option<f32>,
    moves: bool,
}

impl Heat {
    fn hear(&mut self, heat: Option<f32>) -> Option<f32> {
        let heat = heat.filter(|heat| (5.0..=120.0).contains(heat))?;
        let first = *self.first.get_or_insert(heat);
        self.moves |= (first - heat).abs() > f32::EPSILON;
        self.moves.then_some(heat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_program_is_one_line_and_the_busiest_is_first() {
        let running = [
            ("Idle.exe", 0.0, 50),
            ("browser.exe", 40.0, 100),
            ("Browser.exe", 120.0, 200),
            ("big.exe", 0.0, 900),
        ];
        let running = running.map(|(name, used, memory)| (name.to_owned(), used, memory));
        let programs = programs(running.into_iter(), 8);
        let names: Vec<_> = programs.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["browser", "big", "Idle"]);
        assert_eq!((programs[0].count, programs[0].memory), (2, 300));
        assert!((programs[0].used - 20.0).abs() < 0.01);
    }

    #[test]
    fn a_heat_that_never_moves_is_none() {
        let mut heat = Heat::default();
        assert_eq!(heat.hear(Some(27.8)), None);
        assert_eq!(heat.hear(Some(27.8)), None);
        assert_eq!(heat.hear(Some(-273.0)), None);
        assert_eq!(heat.hear(Some(41.0)), Some(41.0));
        assert_eq!(heat.hear(Some(27.8)), Some(27.8));
        assert_eq!(heat.hear(None), None);
    }

    #[test]
    fn this_pc_has_numbers_until_nobody_looks() {
        let (say, hears) = channel();
        let watch = watch(move |monitor| drop(say.send(monitor.unwrap())));
        let monitor = hears.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(!monitor.processor.cores.is_empty());
        assert!((0.0..=100.0).contains(&monitor.processor.used));
        assert!(monitor.memory.used > 0 && monitor.memory.used < monitor.memory.all);
        assert!(!monitor.disks.is_empty() && !monitor.programs.is_empty());
        for card in &monitor.graphics {
            assert!((0.0..=100.0).contains(&card.used), "{card:?}");
        }
        drop(watch);
        let ended = std::iter::repeat_with(|| hears.recv_timeout(Duration::from_secs(20)));
        let mut ended = ended.take(3).filter_map(Result::err);
        assert_eq!(ended.next(), Some(RecvTimeoutError::Disconnected));
    }
}
