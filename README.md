# TaskbarGauge

A small Windows program that shows upload, download, today's total traffic and the load of
CPU, RAM, GPUs and disks (bar and percentage) in the taskbar, to the left of the
notification area.
Written in Rust.

![Display in the taskbar](docs/display.png)

![Statistics window](docs/statistics.png)

The program itself opens no network connection and needs no admin rights. It reads the
byte counters and the load figures of Windows once per second.

## Usage

- **Click:** open the statistics.
- **Drag with the left mouse button:** move the display sideways.
- **Point at the display:** today's upload and download, today's highest speeds and
  the total of this month.
- **Right-click:** today's upload and download, "Show bars" (all bars at
  once), "Statistics", "Settings", "Quit".
- **Settings:** also behind the gear at the bottom right of the statistics. Start with
  Windows, speed in MB/s or Mbit/s, a switch for all bars, a bar for each device (CPU, RAM,
  every GPU and disk), version, project page and data folder. Changes apply immediately. The
  arrow or Esc leads back to the statistics.
- **Statistics:** traffic of the last 14 days and the last 12 months. A dash means
  nothing was recorded for that period. Older data: mouse wheel (over either table),
  arrow keys, Page Up/Down, or a click on a month. Home returns to today, Esc closes
  the window. The chart below the tables shows the speed of the last five minutes, but
  not from before the program started; point at it to read single values. A gray area
  means there is no data, for example during standby.
- **Table / Chart:** the buttons above the days and the months switch between the two views,
  separately for each. The chart shows the same periods with the newest on the right; point
  at a column to read its values.
- **Averages** only include days or months with records and leave out the current one,
  because it is not complete yet. The comparison with the previous month covers the same
  days of both months, up to yesterday.

Autostart remembers the location of the EXE. After moving the file, start the
EXE at its new location and enable "Start with Windows" there again. Only one
instance runs at a time.

## Requirements

Tested on Windows 11 (64-bit) with the taskbar at the bottom. Other Windows versions and
taskbar positions are untested.

Put the EXE into a folder you can write to, not into `C:\Program Files`: it keeps its data
next to itself. If that fails, the display still works, but whatever could not be saved is
lost on exit. The tooltip and the context menu then name the file that cannot be written.

## Building

You need [Rust](https://rustup.rs) (toolchain `stable-x86_64-pc-windows-msvc`, `cargo` in
the PATH) and the Visual Studio C++ build tools with the Windows SDK.

```powershell
.\build.cmd
```

This puts `taskbar-gauge.exe` into the project folder. Quit a running instance
first, otherwise the file is locked. Tests:

```powershell
cargo test --locked
```

With very long project paths (over 260 characters including intermediate files)
the Microsoft linker fails with `LNK1104`.

Debug builds (`cargo run`) run alongside the installed display and keep their own data
in `target\debug`.

## What is counted

- Physical network adapters only. Traffic of VPN and WSL adapters also passes
  through the physical adapter and would otherwise be counted twice.
- Traffic within the local network counts too.
- Today's traffic is upload plus download since midnight, but only while the
  program is running.
- 1 MB is 1024 × 1024 bytes. 1 Mbit is 1,000,000 bits, as internet providers count.
- CPU load is the share of time all cores together were busy. Task Manager also
  considers the clock speed, so its number can differ.
- Bars are yellow from 70 % and red from 90 %.
- GPU load is the load of the busiest engine (3D, copy, video, ...), all programs together.
- Disk load is the share of time the disk was busy, not the space in use.
- GPUs and disks are only queried while one of them shows a bar or the settings are open. A
  selected disk that is not connected has no bar until it is back.

## What is stored

- `taskbar-gauge.txt` next to the EXE: date, upload and download in bytes, distance
  to the notification area in pixels, whether CPU or RAM is shown (1 or 0, for older versions), whether
  speeds are shown in Mbit/s (1 or 0), today's highest upload and download speed in bytes
  per second, whether days and months are shown as a chart (1 or 0 each), names
  of the devices with a bar, whether bars are shown (1 or 0). Saved
  every minute, after changes and on exit.
- `taskbar-gauge-history.csv` next to the EXE: one line per finished day with upload and
  download in bytes. Written when the day changes.
- `taskbar-gauge.bak` and `taskbar-gauge-history.bak`: the previous version of each file.
  It is used if the file is missing or cannot be read, for example after a power failure.
  To start over, delete it as well.
- `taskbar-gauge-backup-1.txt` and `taskbar-gauge-history-backup-1.csv`: the original of a
  file the program could not read completely, for example after saving the history in a
  spreadsheet. Further ones are numbered.
- With autostart enabled, the entry `TaskbarGauge` under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Enabling it also undoes an earlier
  "disabled" in Task Manager.

## Limitations

- The display appears only in the taskbar of the primary monitor.
- Windows has no official interface for windows inside the taskbar, so a Windows
  update may break the display.

## Structure

| File | Content |
|---|---|
| `src/main.rs` | Program flow, one-second timer, mouse and menu |
| `src/meter.rs` | Byte counters of the network adapters |
| `src/load.rs` | CPU and memory load |
| `src/devices.rs` | List of devices for the bars, load of GPUs and disks |
| `src/widget.rs` | Window in the taskbar, drawing |
| `src/tooltip.rs` | Tooltip of the display |
| `src/files.rs` | Reads and replaces files safely, keeps backups |
| `src/store.rs` | Saves today's traffic and the settings |
| `src/history.rs` | Traffic of past days, totals per day and month |
| `src/statistics.rs` | Statistics window |
| `src/settings.rs` | Settings page of the statistics window |
| `src/chart.rs` | Speed samples of the last five minutes, axis of the charts |
| `src/autostart.rs` | Autostart entry |
| `build.rs` | Embeds the manifest and the icon into the EXE |
| `app.manifest` | Scaling, transparent windows inside the taskbar, version of the Windows controls |
| `assets/taskbar-gauge.ico` | Icon |
| `docs/` | Pictures for this file |

The only direct dependency is Microsoft's
[`windows`](https://github.com/microsoft/windows-rs) crate. `Cargo.lock` pins all
versions.

## Versions

The version is set in `Cargo.toml`, changes are listed in the
[changelog](CHANGELOG.md). Work happens on `dev`; `main` only contains released
states, each with a tag `vX.Y.Z`.

## Acknowledgements

The layout of the display was inspired by
[TrafficMonitor](https://github.com/zhongyang219/TrafficMonitor). TaskbarGauge is an
independent project and contains none of its code.

## License

[MIT](LICENSE)
