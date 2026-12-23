//! Reads the byte counters of the network adapters.

use std::collections::HashMap;

use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2};

const HARDWARE_INTERFACE: u8 = 1;
const FILTER_INTERFACE: u8 = 2;

/// Remembers each adapter's counters (sent, received) from the previous call.
#[derive(Default)]
pub struct Meter {
    last: HashMap<u64, (u64, u64)>,
}

impl Meter {
    /// Bytes sent and received since the previous call.
    pub fn read(&mut self) -> (u64, u64) {
        let Some(current) = counters() else { return (0, 0) };
        let (mut up, mut down) = (0, 0);
        for (id, (sent, received)) in &current {
            if let Some((sent_before, received_before)) = self.last.get(id) {
                // Counters restart at 0 after an adapter reset, so never count backwards.
                up += sent.saturating_sub(*sent_before);
                down += received.saturating_sub(*received_before);
            }
        }
        self.last = current;
        (up, down)
    }
}

/// Physical adapters only: traffic of virtual adapters (VPN, WSL) also passes through
/// the physical one and would otherwise be counted twice.
fn counters() -> Option<HashMap<u64, (u64, u64)>> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table).0 != 0 || table.is_null() {
            return None;
        }
        let count = (*table).NumEntries as usize;
        let first = (&raw const (*table).Table).cast::<MIB_IF_ROW2>();
        let result = std::slice::from_raw_parts(first, count)
            .iter()
            .filter(|row| row.InterfaceAndOperStatusFlags._bitfield & (HARDWARE_INTERFACE | FILTER_INTERFACE) == HARDWARE_INTERFACE)
            .map(|row| (row.InterfaceLuid.Value, (row.OutOctets, row.InOctets)))
            .collect();
        FreeMibTable(table.cast());
        Some(result)
    }
}
