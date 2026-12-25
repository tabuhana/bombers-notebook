//! What this PC has sent and received.
#![allow(unsafe_code)]

use std::ptr::null_mut;
use std::slice;

use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2};

/// In its flags, that it is a real one. What goes through another, such as a VPN's, goes
/// through a real one too.
const IS_REAL: u8 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bytes {
    down: u64,
    up: u64,
}

/// Since this PC was started. Nothing at all when Windows doesn't say.
pub fn bytes() -> Bytes {
    let mut table = null_mut();
    let mut bytes = Bytes::default();
    // SAFETY: the table is Windows' own, as long as it says, and given back after.
    unsafe {
        if GetIfTable2(&raw mut table).is_err() || table.is_null() {
            return bytes;
        }
        let rows = (&raw const (*table).Table).cast();
        let rows: &[windows::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2] =
            slice::from_raw_parts(rows, (*table).NumEntries as usize);
        for row in rows {
            if row.InterfaceAndOperStatusFlags._bitfield & IS_REAL != 0 {
                bytes.down += row.InOctets;
                bytes.up += row.OutOctets;
            }
        }
        FreeMibTable(table.cast());
    }
    bytes
}

impl Bytes {
    /// Each second, down and up. One that was unplugged takes its bytes along.
    pub fn since(self, before: Self, seconds: f64) -> (u64, u64) {
        let each = |now: u64, before: u64| {
            let more = now.saturating_sub(before) as f64;
            if seconds > 0.0 {
                (more / seconds).round() as u64
            } else {
                0
            }
        };
        (each(self.down, before.down), each(self.up, before.up))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_counted_each_second_and_never_below_nothing() {
        let before = Bytes { down: 100, up: 900 };
        let now = Bytes { down: 700, up: 200 };
        assert_eq!(now.since(before, 2.0), (300, 0));
        assert_eq!(now.since(before, 0.0), (0, 0));
    }
}
