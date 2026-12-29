# Changelog

All notable changes are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), version numbers
follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.8.0] - 2026-12-30

### Added

- Switch that shows or hides all bars at once, in the context menu and on the settings page.
  The selection of devices is kept.

## [0.7.1] - 2026-12-29

### Changed

- The display appears right after the start. The bars for GPUs and disks follow about a
  second later.

## [0.7.0] - 2026-12-29

### Added

- The bars in the taskbar turn yellow from 70 % and red from 90 %.

### Changed

- The bars in the taskbar are below the name and percentage and take about 40 % less space.
- The display uses the full height of the taskbar and has smaller gaps.
- Numbers from 1000 on have no decimals.

## [0.6.0] - 2026-12-29

### Added

- Settings page in the statistics window, opened with the gear at the bottom right or from
  the context menu. It also shows the version, a link to the project page and a button that
  opens the folder with the data.
- Bars for the load of GPUs and disks. Every device can be switched on and off by itself,
  including CPU and RAM.

### Changed

- The options and the version have moved from the context menu to the settings page.
- The unit of the speeds is chosen with a switch between MB/s and Mbit/s.

## [0.5.0] - 2026-12-29

### Added

- Statistics window: days and months can be shown as a chart instead of a table, with small
  buttons above them. The choice is saved.

### Changed

- The axis of the speed chart fits the highest value more closely.

## [0.4.1] - 2026-12-29

### Fixed

- A crash or power failure no longer resets today's traffic or the history. The data is
  written to the disk before the old file is replaced, and the previous version of both
  files is kept and used if a file is damaged.

## [0.4.0] - 2026-12-23

### Added

- The tooltip shows today's highest upload and download speed.

### Fixed

- Today's traffic, the position and the settings are no longer overwritten if their file
  cannot be read at the start. Reading is repeated for a moment, then the original is kept
  as a backup.

## [0.3.0] - 2026-12-23

### Added

- A click on the display opens the statistics.
- The tooltip and the context menu say when the data cannot be saved, and which file is
  affected.

## [0.2.0] - 2026-12-23

### Added

- Tooltip of the display with today's upload and download and the total of this month.
- Statistics window: totals and averages below both tables, and a comparison of this month
  with the same days of the previous month.
- Speeds can be shown in Mbit/s instead of MB/s (context menu).

### Fixed

- The statistics window no longer extends beyond small or highly scaled screens. Its
  content is drawn smaller if necessary.
- Standby appears as a gap in the speed chart instead of being skipped.

## [0.1.0] - 2026-12-23

### Added

- Upload, download and today's total traffic shown directly in the taskbar, with
  a transparent background and text that matches a light or dark taskbar. Only physical
  network adapters are counted, so VPN traffic is not counted twice.
- CPU and RAM load as bars with percentages. They can be hidden in the context menu.
- Statistics window with the traffic per day and month, back to the oldest record, and
  the speed of the last five minutes.
- The traffic of each finished day is kept in `taskbar-gauge-history.csv`. A file with
  unreadable lines is kept as a backup before a new one is written.
- Drag the display sideways with the left mouse button; the position is saved.
- Context menu with the version, today's upload and download, statistics, autostart and
  quit.
