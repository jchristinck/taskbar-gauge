# TaskbarGauge

A small Windows program that shows upload, download, today's total traffic and the CPU
and RAM load (bar and percentage) in the taskbar, to the left of the notification area.
Written in Rust.

```
↑: 0.38 MB/s   Total traffic:
↓: 0.04 MB/s      8.56 GB
```

The program opens no network connection and needs no admin rights. It reads the
byte counters and the load figures of Windows once per second.

## Usage

- **Drag with the left mouse button:** move the display sideways.
- **Right-click:** version, today's upload and download, "Statistics", "Show CPU
  and RAM", "Start with Windows", "Quit".
- **Statistics:** traffic of the last 14 days and the last 12 months. A dash means
  nothing was recorded for that period. Older data: mouse wheel (over either table),
  arrow keys, Page Up/Down, or a click on a month. Home returns to today, Esc closes
  the window. The chart below the tables shows the speed of the last five minutes since
  the program started; point at it to read single values.

Autostart remembers the location of the EXE. After moving the file, start the
EXE at its new location and enable "Start with Windows" there again. Only one
instance runs at a time.

## Requirements

Tested on Windows 11 (64-bit) with the taskbar at the bottom. Other Windows versions and
taskbar positions are untested.

Put the EXE into a folder you can write to, not into `C:\Program Files`: it keeps its data
next to itself. If that fails, the display still works, but today's traffic, the history
and the position are lost on exit, without a message.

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
- 1 MB is 1024 × 1024 bytes.
- CPU load is the share of time all cores together were busy. Task Manager also
  considers the clock speed, so its number can differ.

## What is stored

- `taskbar-gauge.txt` next to the EXE: date, upload and download in bytes, distance
  to the notification area in pixels, whether CPU and RAM are shown (1 or 0). Saved every
  minute, after changes and on exit.
- `taskbar-gauge-history.csv` next to the EXE: one line per finished day with upload and
  download in bytes. Written when the day changes. If the file contains lines the
  program cannot read, for example after saving it in a spreadsheet, the original is kept
  as `taskbar-gauge-history-backup-1.csv` before a new one is written.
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
| `src/widget.rs` | Window in the taskbar, drawing |
| `src/store.rs` | Saves today's traffic and the settings |
| `src/history.rs` | Traffic of past days, totals per day and month |
| `src/statistics.rs` | Statistics window |
| `src/chart.rs` | Speed samples of the last five minutes |
| `src/autostart.rs` | Autostart entry |
| `build.rs` | Embeds the manifest and the icon into the EXE |
| `app.manifest` | Scaling, transparent windows inside the taskbar |
| `assets/taskbar-gauge.ico` | Icon |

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
