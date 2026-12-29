//! Load of the devices that can have a bar in the taskbar: CPU, memory, GPUs and disks.
//! GPUs and disks come from the performance counters of Windows, which need no admin rights.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use windows::Win32::System::Performance::*;
use windows::core::{PCWSTR, w};

use crate::load::{self, CpuMeter};

pub const CPU: &str = "cpu";
pub const MEMORY: &str = "ram";
const GPU_PREFIX: &str = "gpu:";
const DISK_PREFIX: &str = "disk:";

#[derive(Debug, PartialEq)]
pub struct Device {
    /// Identifies the device in the settings file, also after a restart of Windows
    pub key: String,
    /// Short name for the taskbar
    pub label: String,
    pub name: String,
    /// From 0.0 to 1.0
    pub load: f64,
}

impl Device {
    fn new(key: &str, label: &str, name: &str, load: f64) -> Self {
        // These characters separate the entries of the settings file.
        let key = key.replace([';', '|'], " ");
        Self { key, label: label.to_string(), name: name.to_string(), load: load.clamp(0.0, 1.0) }
    }
}

/// GPUs and disks are only queried while they are needed.
#[derive(Default)]
pub struct Monitor {
    cpu: CpuMeter,
    gpus: Option<Gpus>,
    disks: Option<Counter>,
}

impl Monitor {
    /// Call once per second. `wanted`: keys of the selected devices. `all`: also list the others.
    pub fn read(&mut self, wanted: &[String], all: bool) -> Vec<Device> {
        let mut devices = vec![
            Device::new(CPU, "CPU", "CPU", self.cpu.read()),
            Device::new(MEMORY, "RAM", "RAM", load::memory()),
        ];
        devices.extend(self.gpus_and_disks(wanted, all));
        devices
    }

    pub fn gpus_and_disks(&mut self, wanted: &[String], all: bool) -> Vec<Device> {
        let needed = |prefix| all || wanted.iter().any(|key| key.starts_with(prefix));
        if !needed(GPU_PREFIX) {
            self.gpus = None;
        } else if self.gpus.is_none() {
            self.gpus = Gpus::new();
        }
        if !needed(DISK_PREFIX) {
            self.disks = None;
        } else if self.disks.is_none() {
            self.disks = Counter::new(w!(r"\PhysicalDisk(*)\% Idle Time"));
        }
        let mut devices = self.gpus.as_mut().map(Gpus::read).unwrap_or_default();
        devices.extend(self.disks.as_mut().map(|counter| disks(counter.read())).unwrap_or_default());
        devices
    }
}

/// Instances look like `0 C: D:`, with the number of the disk and its drive letters.
fn disks(instances: Vec<(String, f64)>) -> Vec<Device> {
    let mut disks: Vec<_> = instances
        .into_iter()
        .filter_map(|(instance, idle)| {
            let (number, letters) = instance.split_once(' ').unwrap_or((&instance, ""));
            let number: u32 = number.parse().ok()?; // not `_Total`
            // Numbers may change with the next start, drive letters rarely do.
            let label = letters.split(' ').next().filter(|letter| !letter.is_empty()).map_or(format!("#{number}"), str::to_string);
            let name = if letters.is_empty() { format!("Disk {number}") } else { format!("Disk {number} ({letters})") };
            Some((number, Device::new(&format!("{DISK_PREFIX}{label}"), &label, &name, 1.0 - idle / 100.0)))
        })
        .collect();
    disks.sort_by_key(|(number, _)| *number);
    disks.into_iter().map(|(_, device)| device).collect()
}

struct Adapter {
    /// Changes with every start of Windows and after a driver update
    id: u64,
    name: String,
    /// Drawing by the CPU, not a real device
    software: bool,
}

struct Gpus {
    counter: Counter,
    adapters: Vec<Adapter>,
    seen: BTreeSet<u64>,
}

impl Gpus {
    fn new() -> Option<Self> {
        let counter = Counter::new(w!(r"\GPU Engine(*)\Utilization Percentage"))?;
        Some(Self { counter, adapters: adapters(), seen: BTreeSet::new() })
    }

    fn read(&mut self) -> Vec<Device> {
        let loads = gpu_loads(&self.counter.read());
        let known = self.seen.len();
        self.seen.extend(loads.keys());
        if self.seen.len() > known {
            self.adapters = adapters();
        }
        gpus(&self.adapters, &loads)
    }
}

fn adapters() -> Vec<Adapter> {
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return Vec::new() };
    let mut adapters: Vec<Adapter> = Vec::new();
    for index in 0.. {
        let Ok(description) = (unsafe { factory.EnumAdapters1(index).and_then(|adapter| adapter.GetDesc1()) }) else { break };
        let id = (description.AdapterLuid.HighPart as u32 as u64) << 32 | u64::from(description.AdapterLuid.LowPart);
        if adapters.iter().all(|adapter| adapter.id != id) {
            let name = String::from_utf16_lossy(&description.Description);
            let software = description.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0;
            adapters.push(Adapter { id, name: name.trim_end_matches('\0').trim().to_string(), software });
        }
    }
    adapters
}

fn gpus(adapters: &[Adapter], loads: &HashMap<u64, f64>) -> Vec<Device> {
    let real: Vec<_> = adapters.iter().filter(|adapter| !adapter.software).collect();
    let mut devices: Vec<Device> = Vec::new();
    for (index, adapter) in real.iter().enumerate() {
        let label = if real.len() == 1 { "GPU".to_string() } else { format!("GPU{index}") };
        // Two identical cards still need different keys.
        let twins = real[..index].iter().filter(|other| other.name == adapter.name).count();
        let key = if twins == 0 { format!("{GPU_PREFIX}{}", adapter.name) } else { format!("{GPU_PREFIX}{} #{}", adapter.name, twins + 1) };
        let load = loads.get(&adapter.id).copied().unwrap_or(0.0) / 100.0;
        devices.push(Device::new(&key, &label, &format!("{label}: {}", adapter.name), load));
    }
    devices
}

/// Load per adapter in percent. Like Task Manager: each engine adds up all programs, and the
/// busiest engine counts.
fn gpu_loads(instances: &[(String, f64)]) -> HashMap<u64, f64> {
    let mut engines: BTreeMap<(u64, &str), f64> = BTreeMap::new();
    for (instance, load) in instances {
        if let Some(engine) = engine(instance) {
            *engines.entry(engine).or_default() += load;
        }
    }
    let mut loads = HashMap::new();
    for ((adapter, _), load) in engines {
        let highest = loads.entry(adapter).or_insert(0.0);
        *highest = load.max(*highest);
    }
    loads
}

/// Adapter and engine of an instance like `pid_4_luid_0x00000000_0x0000E0B3_phys_0_eng_3_engtype_3D`
fn engine(instance: &str) -> Option<(u64, &str)> {
    let (_, rest) = instance.split_once("luid_0x")?;
    let (high, rest) = rest.split_once("_0x")?;
    let (low, rest) = rest.split_once('_')?;
    let (engine, _) = rest.split_once("_engtype")?;
    Some((u64::from_str_radix(high, 16).ok()? << 32 | u64::from_str_radix(low, 16).ok()?, engine))
}

/// A performance counter with all its instances
struct Counter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    /// Kept between calls, there can be hundreds of instances
    buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W>,
}

impl Counter {
    /// `path`: English name, it works in every language of Windows
    fn new(path: PCWSTR) -> Option<Self> {
        let mut new = Self { query: PDH_HQUERY::default(), counter: PDH_HCOUNTER::default(), buffer: Vec::new() };
        unsafe {
            if PdhOpenQueryW(None, 0, &mut new.query) != 0 || PdhAddEnglishCounterW(new.query, path, 0, &mut new.counter) != 0 {
                return None;
            }
            PdhCollectQueryData(new.query); // values are averages since the previous call
        }
        Some(new)
    }

    /// Name and value of each instance
    fn read(&mut self) -> Vec<(String, f64)> {
        unsafe {
            PdhCollectQueryData(self.query);
            loop {
                let mut bytes = size_of_val(&self.buffer[..]) as u32;
                let mut count = 0;
                let items = (bytes > 0).then_some(self.buffer.as_mut_ptr());
                match PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, items) {
                    0 => {
                        let valid = |item: &&PDH_FMT_COUNTERVALUE_ITEM_W| item.FmtValue.CStatus <= PDH_CSTATUS_NEW_DATA;
                        let read = |item: &PDH_FMT_COUNTERVALUE_ITEM_W| (item.szName.to_string().unwrap_or_default(), item.FmtValue.Anonymous.doubleValue);
                        return self.buffer.iter().take(count as usize).filter(valid).map(read).collect();
                    }
                    PDH_MORE_DATA if bytes as usize > size_of_val(&self.buffer[..]) => {
                        let items = bytes as usize / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() + 64; // room for new programs
                        self.buffer.resize(items, Default::default());
                    }
                    _ => return Vec::new(),
                }
            }
        }
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instances(values: &[(&str, f64)]) -> Vec<(String, f64)> {
        values.iter().map(|(name, value)| (name.to_string(), *value)).collect()
    }

    #[test]
    fn disks_are_named_after_their_letters() {
        let devices = disks(instances(&[("_Total", 50.0), ("2", 100.0), ("0 C: D:", 75.0), ("1 E:", 101.0)]));
        let expected = [
            Device::new("disk:C:", "C:", "Disk 0 (C: D:)", 0.25),
            Device::new("disk:E:", "E:", "Disk 1 (E:)", 0.0),
            Device::new("disk:#2", "#2", "Disk 2", 0.0),
        ];
        assert_eq!(devices, expected);
    }

    #[test]
    fn busiest_engine_of_all_programs_counts() {
        let loads = gpu_loads(&instances(&[
            ("pid_4_luid_0x00000000_0x0000E0B3_phys_0_eng_0_engtype_3D", 20.0),
            ("pid_8_luid_0x00000000_0x0000E0B3_phys_0_eng_0_engtype_3D", 15.0),
            ("pid_8_luid_0x00000000_0x0000E0B3_phys_0_eng_1_engtype_Copy", 30.0),
            ("pid_8_luid_0x00000001_0x00000002_phys_0_eng_1_engtype_Video Decode 1", 5.0),
            ("something else", 99.0),
        ]));
        assert_eq!(loads, HashMap::from([(0xE0B3, 35.0), (1 << 32 | 2, 5.0)]));
    }

    #[test]
    fn gpus_are_numbered_and_twins_differ() {
        let adapter = |id, name: &str, software| Adapter { id, name: name.to_string(), software };
        let loads = HashMap::from([(1, 50.0), (2, 130.0)]);
        let one = gpus(&[adapter(1, "Card", false), adapter(9, "Basic", true)], &loads);
        assert_eq!(one, [Device::new("gpu:Card", "GPU", "GPU: Card", 0.5)]);
        let two = gpus(&[adapter(1, "Card", false), adapter(2, "Card", false)], &loads);
        assert_eq!((two[0].key.as_str(), two[1].key.as_str()), ("gpu:Card", "gpu:Card #2"));
        assert_eq!((two[1].label.as_str(), two[1].load), ("GPU1", 1.0));
    }

    #[test]
    fn counters_deliver_plausible_values() {
        let mut monitor = Monitor::default();
        let selected = monitor.read(&[], false);
        assert_eq!(selected.len(), 2); // CPU and memory
        assert!(monitor.gpus.is_none() && monitor.disks.is_none());
        let devices = monitor.read(&[], true);
        assert!(devices.iter().any(|device| device.key.starts_with(DISK_PREFIX)));
        assert!(devices.iter().all(|device| (0.0..=1.0).contains(&device.load)));
        let keys: BTreeSet<_> = devices.iter().map(|device| &device.key).collect();
        assert_eq!(keys.len(), devices.len());
    }
}
