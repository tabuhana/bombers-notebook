//! The graphics cards, and how warm this PC is. Windows tells a normal program both.
#![allow(unsafe_code)]

use std::collections::BTreeMap;

use shared::see::{Graphics, Room};
use windows::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID,
    D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo,
    KMTQAITYPE_ADAPTERPERFDATA,
};
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
};
use windows::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
    PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::core::{HSTRING, PCWSTR};

/// One with less of its own lives off the PC's memory.
const ITS_OWN: u64 = 512 * 1024 * 1024;

pub struct Cards {
    cards: Vec<Card>,
    counters: Option<Counters>,
}

struct Card {
    name: String,
    id: LUID,
    /// As Windows' counters call it.
    called: String,
    own: u64,
    shared: u64,
}

/// By what each is counted for.
type Counted = Vec<(String, f64)>;

impl Cards {
    /// One that can't be asked is left out, and what isn't told is nothing.
    pub fn open() -> Self {
        Self {
            cards: cards().unwrap_or_default(),
            counters: Counters::open(),
        }
    }

    pub fn refresh(&mut self) {
        if let Some(counters) = &self.counters {
            counters.refresh();
        }
    }

    pub fn look(&self) -> Vec<Graphics> {
        let read = |which: fn(&Counters) -> PDH_HCOUNTER| {
            let counters = self.counters.as_ref();
            counters.map_or_else(Vec::new, |counters| counters.read(which(counters)))
        };
        let engines = read(|counters| counters.engines);
        let own = read(|counters| counters.own);
        let shared = read(|counters| counters.shared);
        let cards = self.cards.iter();
        cards
            .map(|card| {
                let (mut used, mut all) = (sum(&own, &card.called), card.own);
                if all < ITS_OWN {
                    used += sum(&shared, &card.called);
                    all += card.shared;
                }
                Graphics {
                    name: card.name.clone(),
                    used: busiest(&engines, &card.called),
                    memory: Room { used, all },
                    heat: heat(card.id),
                }
            })
            .collect()
    }

    /// The warmest place the PC tells of, in Celsius.
    pub fn zone_heat(&self) -> Option<f32> {
        let counters = self.counters.as_ref()?;
        let zones = counters.read(counters.heat).into_iter();
        // In tenths, from the coldest there is.
        let zones = zones.map(|(_, heat)| (heat / 10.0 - 273.15) as f32);
        zones.max_by(f32::total_cmp)
    }
}

/// A card has many engines, each used by many programs. As in Windows' own Task Manager, it is
/// as busy as its busiest one.
fn busiest(engines: &Counted, card: &str) -> f32 {
    let mut each: BTreeMap<&str, f64> = BTreeMap::new();
    for (name, used) in engines {
        if let Some((_, engine)) = name.split_once(card) {
            *each.entry(engine).or_default() += used;
        }
    }
    let busiest = each.into_values().fold(0.0, f64::max);
    busiest.clamp(0.0, 100.0) as f32
}

fn sum(memory: &Counted, card: &str) -> u64 {
    let of_it = memory.iter().filter(|(name, _)| name.contains(card));
    of_it.map(|(_, bytes)| *bytes as u64).sum()
}

fn called(id: LUID) -> String {
    format!("luid_0x{:08x}_0x{:08x}_", id.HighPart, id.LowPart)
}

fn cards() -> windows::core::Result<Vec<Card>> {
    let mut cards = Vec::new();
    // SAFETY: only reading, each from what the one before gave.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for n in 0.. {
            let Ok(card) = factory.EnumAdapters1(n) else {
                break;
            };
            let card: DXGI_ADAPTER_DESC1 = card.GetDesc1()?;
            if card.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let name = String::from_utf16_lossy(&card.Description);
            cards.push(Card {
                name: name.trim_end_matches('\0').trim().into(),
                id: card.AdapterLuid,
                called: called(card.AdapterLuid),
                own: card.DedicatedVideoMemory as u64,
                shared: card.SharedSystemMemory as u64,
            });
        }
    }
    Ok(cards)
}

/// In Celsius. Its driver tells Windows, or doesn't.
fn heat(id: LUID) -> Option<f32> {
    let mut opened = D3DKMT_OPENADAPTERFROMLUID {
        AdapterLuid: id,
        hAdapter: 0,
    };
    let mut told = D3DKMT_ADAPTER_PERFDATA::default();
    // SAFETY: the answer has the size that is said, and what was opened is closed.
    let is_told = unsafe {
        if D3DKMTOpenAdapterFromLuid(&raw mut opened).is_err() {
            return None;
        }
        let mut asked = D3DKMT_QUERYADAPTERINFO {
            hAdapter: opened.hAdapter,
            Type: KMTQAITYPE_ADAPTERPERFDATA,
            pPrivateDriverData: (&raw mut told).cast(),
            PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
        };
        let is_told = D3DKMTQueryAdapterInfo(&raw mut asked).is_ok();
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
            hAdapter: opened.hAdapter,
        });
        is_told
    };
    let heat = told.Temperature as f32 / 10.0;
    (is_told && (1.0..=150.0).contains(&heat)).then_some(heat)
}

struct Counters {
    all: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    own: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
    heat: PDH_HCOUNTER,
}

impl Counters {
    fn open() -> Option<Self> {
        let mut all = PDH_HQUERY::default();
        // SAFETY: what is opened is closed when it is dropped. One that Windows doesn't have
        // stays empty, and reads as nothing.
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &raw mut all) != 0 {
                return None;
            }
            let add = |name: &str| {
                let mut counter = PDH_HCOUNTER::default();
                let _ = PdhAddEnglishCounterW(all, &HSTRING::from(name), 0, &raw mut counter);
                counter
            };
            Some(Self {
                all,
                engines: add(r"\GPU Engine(*)\Utilization Percentage"),
                own: add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
                shared: add(r"\GPU Adapter Memory(*)\Shared Usage"),
                heat: add(r"\Thermal Zone Information(*)\High Precision Temperature"),
            })
        }
    }

    fn refresh(&self) {
        // SAFETY: it is open for as long as this is here.
        let _ = unsafe { PdhCollectQueryData(self.all) };
    }

    /// Empty until there were two looks to count between.
    fn read(&self, counter: PDH_HCOUNTER) -> Counted {
        if counter.is_invalid() {
            return Vec::new();
        }
        let (mut bytes, mut count) = (0, 0);
        let one = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: Windows says first how much it needs. The names are inside of it, so they
        // are copied before it goes.
        unsafe {
            let read = |bytes: *mut u32, count: *mut u32, to| {
                PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, bytes, count, to)
            };
            if read(&raw mut bytes, &raw mut count, None) != PDH_MORE_DATA {
                return Vec::new();
            }
            let mut items =
                vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); (bytes as usize).div_ceil(one)];
            if read(&raw mut bytes, &raw mut count, Some(items.as_mut_ptr())) != 0 {
                return Vec::new();
            }
            let items = items.iter().take(count as usize);
            let good = [PDH_CSTATUS_VALID_DATA, PDH_CSTATUS_NEW_DATA];
            items
                .filter(|item| good.contains(&item.FmtValue.CStatus))
                .filter_map(|item| {
                    let name = item.szName.to_string().ok()?;
                    Some((name.to_lowercase(), item.FmtValue.Anonymous.doubleValue))
                })
                .collect()
        }
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        // SAFETY: nothing else has it.
        let _ = unsafe { PdhCloseQuery(self.all) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_is_as_busy_as_its_busiest_engine() {
        let id = LUID {
            LowPart: 0xE7A1,
            HighPart: 0,
        };
        let card = called(id);
        let counted = |name: &str, used| (name.to_lowercase(), used);
        let engines = vec![
            counted(
                "pid_1_luid_0x00000000_0x0000E7A1_phys_0_eng_0_engtype_3D",
                30.0,
            ),
            counted(
                "pid_2_luid_0x00000000_0x0000E7A1_phys_0_eng_0_engtype_3D",
                25.0,
            ),
            counted(
                "pid_2_luid_0x00000000_0x0000E7A1_phys_0_eng_5_engtype_Copy",
                40.0,
            ),
            counted(
                "pid_2_luid_0x00000000_0x0000FFFF_phys_0_eng_0_engtype_3D",
                90.0,
            ),
        ];
        assert!((busiest(&engines, &card) - 55.0).abs() < 0.01);
        assert!(busiest(&engines, "luid_none_").abs() < 0.01);
    }
}
