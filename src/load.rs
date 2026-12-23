//! CPU and memory load, each from 0.0 to 1.0.

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

/// Remembers the CPU times (idle, total) from the previous call.
#[derive(Default)]
pub struct CpuMeter {
    last: (u64, u64),
}

impl CpuMeter {
    /// Average load of all cores since the previous call
    pub fn read(&mut self) -> f64 {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() {
            return 0.0;
        }
        // Windows counts idle time as part of the kernel time.
        let current = (ticks(idle), ticks(kernel) + ticks(user));
        let load = busy_share(self.last, current);
        self.last = current;
        load
    }
}

fn busy_share(before: (u64, u64), now: (u64, u64)) -> f64 {
    let (idle, total) = (now.0.saturating_sub(before.0), now.1.saturating_sub(before.1));
    if total == 0 { 0.0 } else { (1.0 - idle as f64 / total as f64).clamp(0.0, 1.0) }
}

fn ticks(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

/// Share of the physical memory in use
pub fn memory() -> f64 {
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let result = unsafe { GlobalMemoryStatusEx(&mut status) };
    if result.is_err() { 0.0 } else { f64::from(status.dwMemoryLoad) / 100.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_share_is_the_time_not_idle() {
        assert_eq!(busy_share((0, 0), (75, 100)), 0.25);
        assert_eq!(busy_share((75, 100), (75, 200)), 1.0);
        assert_eq!(busy_share((75, 100), (75, 100)), 0.0);
    }

    #[test]
    fn memory_load_is_plausible() {
        assert!((0.01..=1.0).contains(&memory()));
    }
}
