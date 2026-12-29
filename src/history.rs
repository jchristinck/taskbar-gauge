//! Traffic of past days, stored as CSV: date;upload;download (in bytes)

use std::collections::BTreeMap;
use std::fmt;
use std::ops::AddAssign;
use std::path::Path;

use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::files::{keep_as_backup, previous_version, read_file, replace_file};

const HEADER: &str = "Date;Upload;Download";
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December",
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Traffic {
    pub up: u64,
    pub down: u64,
}

impl Traffic {
    pub fn total(self) -> u64 {
        self.up + self.down
    }
}

impl AddAssign for Traffic {
    fn add_assign(&mut self, other: Self) {
        self.up += other.up;
        self.down += other.down;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl Date {
    pub fn today() -> Self {
        let now = unsafe { GetLocalTime() };
        Self { year: now.wYear.into(), month: now.wMonth.into(), day: now.wDay.into() }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('-').map(|part| part.parse().ok());
        let date = Self { year: parts.next()??, month: parts.next()??, day: parts.next()?? };
        // Converting back and forth reveals invalid days such as February 31.
        (parts.next().is_none() && (1..=12).contains(&date.month) && Self::from_number(date.number()) == date)
            .then_some(date)
    }

    /// Sequential day number, 0 is 1970-01-01 (Howard Hinnant's "days_from_civil" algorithm).
    fn number(self) -> i64 {
        let year = if self.month <= 2 { self.year - 1 } else { self.year };
        let era = year.div_euclid(400);
        let year_of_era = year.rem_euclid(400);
        let day_of_year = (153 * ((self.month + 9) % 12) + 2) / 5 + self.day - 1;
        era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
    }

    fn from_number(number: i64) -> Self {
        let shifted = number + 719_468;
        let era = shifted.div_euclid(146_097);
        let day_of_era = shifted.rem_euclid(146_097);
        let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted_month = (5 * day_of_year + 2) / 153;
        let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
        Self {
            year: year_of_era + era * 400 + i64::from(month <= 2),
            month,
            day: day_of_year - (153 * shifted_month + 2) / 5 + 1,
        }
    }

    /// How many days ago the month `months_back` months before this date ended (0 for the current one).
    pub fn days_since_month(self, months_back: i64) -> i64 {
        let (year, month) = self.month_before(months_back - 1);
        (self.number() - Self { year, month, day: 1 }.number() + 1).max(0)
    }

    /// Year and month `months` months before this date
    fn month_before(self, months: i64) -> (i64, i64) {
        let index = self.year * 12 + self.month - 1 - months;
        (index.div_euclid(12), index.rem_euclid(12) + 1)
    }

    fn weekday(self) -> &'static str {
        WEEKDAYS[(self.number() + 3).rem_euclid(7) as usize] // 1970-01-01 was a Thursday
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct History {
    days: BTreeMap<Date, Traffic>,
    changed: bool,
    /// The file contains something this program cannot read. It is kept as a backup before
    /// a new one is written.
    damaged: bool,
}

/// One row of the statistics. `None`: nothing was recorded for this period.
#[derive(Debug, PartialEq)]
pub struct Row {
    pub label: String,
    /// Day of the month or name of the month, for the chart
    pub short: String,
    /// The same as `label` with the year, for headings
    pub period: String,
    pub traffic: Option<Traffic>,
}

/// Traffic of this month up to yesterday and of the same days of the month before
#[derive(Debug, PartialEq)]
pub struct Comparison {
    pub label: String,
    pub current: Traffic,
    pub previous: Traffic,
}

pub fn total(rows: &[Row]) -> Option<Traffic> {
    rows.iter().filter_map(|row| row.traffic).reduce(|mut sum, traffic| {
        sum += traffic;
        sum
    })
}

/// Average of the periods with records
pub fn average(rows: &[Row]) -> Option<Traffic> {
    let count = rows.iter().filter(|row| row.traffic.is_some()).count() as u64;
    total(rows).map(|sum| Traffic { up: sum.up / count, down: sum.down / count })
}

impl History {
    /// Unreadable lines are skipped. Days missing for that reason come from the previous version.
    pub fn load(path: &Path) -> Self {
        let mut history = match read_file(path) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self { damaged: true, ..Self::default() },
        };
        if history.damaged || history.days.is_empty() {
            let previous = Self::parse(&read_file(&previous_version(path)).unwrap_or_default());
            for (date, traffic) in previous.days {
                history.days.entry(date).or_insert_with(|| {
                    history.changed = true;
                    traffic
                });
            }
        }
        history
    }

    fn parse(text: &str) -> Self {
        let mut history = Self::default();
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            match parse_line(line) {
                Some((date, traffic)) => {
                    history.days.insert(date, traffic);
                }
                None => history.damaged |= !line.is_empty() && line != HEADER,
            }
        }
        history
    }

    fn to_csv(&self) -> String {
        let mut text = format!("{HEADER}\r\n");
        for (date, traffic) in &self.days {
            text += &format!("{date};{};{}\r\n", traffic.up, traffic.down);
        }
        text
    }

    /// Only writes after a change. Returns `false` while the data is not saved yet.
    pub fn save(&mut self, path: &Path) -> bool {
        if !self.changed {
            return true;
        }
        if self.damaged {
            if !keep_as_backup(path) {
                return false;
            }
            self.damaged = false;
        }
        self.changed = !replace_file(path, &self.to_csv());
        !self.changed
    }

    pub fn insert(&mut self, date: Date, traffic: Traffic) {
        if traffic.total() > 0 {
            self.days.insert(date, traffic);
            self.changed = true;
        }
    }

    pub fn get(&self, date: Date) -> Option<Traffic> {
        self.days.get(&date).copied()
    }

    /// Number of days and months from the oldest record up to today
    pub fn span(&self, today: Date) -> (i64, i64) {
        let oldest = self.days.keys().next().copied().unwrap_or(today).min(today);
        let months = (today.year - oldest.year) * 12 + today.month - oldest.month;
        (today.number() - oldest.number() + 1, months + 1)
    }

    /// `None` on the first day of a month and if one of the two periods has no records.
    pub fn month_comparison(&self, today: Date) -> Option<Comparison> {
        let last = today.day - 1; // today is not complete yet
        if last == 0 {
            return None;
        }
        let first = Date { day: 1, ..today };
        let (year, month) = today.month_before(1);
        let first_before = Date { year, month, day: 1 };
        let last_before = last.min(first.number() - first_before.number()); // the month before may be shorter
        let sum = |first: Date, last| {
            self.days.range(first..=Date { day: last, ..first }).map(|(_, traffic)| *traffic).reduce(|mut sum, traffic| {
                sum += traffic;
                sum
            })
        };
        let name = |month: i64| &MONTHS[month as usize - 1][..3];
        Some(Comparison {
            label: format!("1–{last} {} vs. 1–{last_before} {}", name(today.month), name(month)),
            current: sum(first, last)?,
            previous: sum(first_before, last_before)?,
        })
    }

    /// `count` days going back in time, starting `skip` days before today.
    pub fn last_days(&self, today: Date, current: Traffic, skip: i64, count: i64) -> Vec<Row> {
        (skip..skip + count)
            .map(|back| {
                let date = Date::from_number(today.number() - back);
                let label = match back {
                    0 => "Today".to_string(),
                    1 => "Yesterday".to_string(),
                    _ => format!("{} {} {}", date.weekday(), date.day, &MONTHS[date.month as usize - 1][..3]),
                };
                let period = format!("{} {} {}", date.day, &MONTHS[date.month as usize - 1][..3], date.year);
                Row { label, short: date.day.to_string(), period, traffic: if back == 0 { Some(current) } else { self.get(date) } }
            })
            .collect()
    }

    /// `count` months going back in time, starting `skip` months before the current one.
    pub fn last_months(&self, today: Date, current: Traffic, skip: i64, count: i64) -> Vec<Row> {
        (skip..skip + count)
            .map(|back| {
                let (year, month) = today.month_before(back);
                let mut traffic = (back == 0).then_some(current);
                let (first, last) = (Date { year, month, day: 1 }, Date { year, month, day: 31 });
                for (date, day) in self.days.range(first..=last) {
                    if *date != today {
                        *traffic.get_or_insert_default() += *day;
                    }
                }
                let label = format!("{} {year}", MONTHS[month as usize - 1]);
                Row { period: label.clone(), label, short: MONTHS[month as usize - 1][..3].to_string(), traffic }
            })
            .collect()
    }
}

fn parse_line(line: &str) -> Option<(Date, Traffic)> {
    let mut parts = line.split(';');
    let date = Date::parse(parts.next()?)?;
    Some((date, Traffic { up: parts.next()?.parse().ok()?, down: parts.next()?.parse().ok()? }))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn date(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    #[test]
    fn dates_convert_both_ways() {
        assert_eq!(date("1970-01-01").number(), 0);
        assert_eq!(date("2000-03-01").number() - date("2000-02-28").number(), 2); // leap year
        for number in -1000..40_000 {
            assert_eq!(Date::from_number(number).number(), number);
        }
        assert_eq!(date("2026-12-23").weekday(), "Wed");
        for text in ["2026-02-30", "2026-13-01", "2026-12", "2026-12-23-1", "", "x"] {
            assert_eq!(Date::parse(text), None, "{text}");
        }
    }

    #[test]
    fn csv_round_trip_skips_broken_lines() {
        let history = History::parse("Date;Upload;Download\r\n2026-12-01;1;2\r\nbroken\r\n2026-12-02;3\r\n2026-12-03;5;6\r\n");
        assert_eq!(history.days.len(), 2);
        assert!(history.damaged);
        let clean = History::parse(&history.to_csv());
        assert_eq!(clean.days, history.days);
        assert!(!clean.damaged);
        assert!(!History::parse("\u{feff}Date;Upload;Download\r\n\r\n").damaged);
    }

    #[test]
    fn unreadable_data_is_kept_as_a_backup() {
        let folder = std::env::temp_dir().join(format!("taskbar-gauge-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("history.csv");
        let new_day = |history: &mut History| history.insert(date("2026-12-03"), Traffic { up: 1, down: 2 });

        // Dates as a spreadsheet may write them, then a file that is not text at all
        let contents: [&[u8]; 2] = [b"Date;Upload;Download\r\n01.12.2026;5;6\r\n2026-12-02;3;4\r\n", b"\xff\xfe\x00"];
        for (number, content) in contents.iter().enumerate() {
            fs::write(&path, content).unwrap();
            let mut history = History::load(&path);
            assert!(history.save(&path)); // nothing to save yet
            assert_eq!(fs::read(&path).unwrap(), *content);
            new_day(&mut history);
            assert!(history.save(&path));
            let backup = folder.join(format!("history-backup-{}.csv", number + 1));
            assert_eq!(fs::read(backup).unwrap(), *content);
            assert_eq!(History::load(&path).days, history.days);
        }

        // An intact file needs no backup
        let mut history = History::load(&path);
        new_day(&mut history);
        assert!(history.save(&path));
        assert!(!folder.join("history-backup-3.csv").exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn damaged_or_missing_history_is_restored_from_the_previous_version() {
        let folder = std::env::temp_dir().join(format!("taskbar-gauge-restore-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("history.csv");
        let mut history = History::default();
        for day in ["2026-12-01", "2026-12-02"] {
            history.insert(date(day), Traffic { up: 1, down: 2 });
            assert!(history.save(&path));
        }

        fs::write(&path, [0; 60]).unwrap(); // as after a power failure
        let mut restored = History::load(&path);
        assert_eq!(restored.days.keys().copied().collect::<Vec<_>>(), [date("2026-12-01")]);
        assert!(restored.save(&path)); // repairs the file right away
        assert_eq!(fs::read(folder.join("history-backup-1.csv")).unwrap(), [0; 60]);
        assert_eq!(History::load(&path), History { days: restored.days, ..History::default() });

        fs::rename(&path, previous_version(&path)).unwrap();
        assert_eq!(History::load(&path).days.len(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn days_go_back_across_the_year() {
        let history = History::parse("2025-12-31;1;2\n2025-12-30;3;4");
        let rows = history.last_days(date("2026-01-01"), Traffic { up: 9, down: 9 }, 0, 4);
        let labels: Vec<_> = rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(labels, ["Today", "Yesterday", "Tue 30 Dec", "Mon 29 Dec"]);
        assert_eq!((rows[0].short.as_str(), rows[1].short.as_str()), ("1", "31"));
        assert_eq!(rows[0].traffic, Some(Traffic { up: 9, down: 9 }));
        assert_eq!(rows[2].traffic, Some(Traffic { up: 3, down: 4 }));
        assert_eq!(rows[3].traffic, None);

        let older = history.last_days(date("2026-01-01"), Traffic::default(), 2, 2);
        assert_eq!(older, rows[2..]);
    }

    #[test]
    fn span_and_month_jumps_count_back_from_today() {
        let today = date("2026-01-10");
        assert_eq!(History::default().span(today), (1, 1));
        assert_eq!(History::parse("2025-11-30;1;1").span(today), (42, 3));
        assert_eq!(History::parse("2027-01-01;1;1").span(today), (1, 1)); // clock set back
        assert_eq!(today.days_since_month(0), 0);
        assert_eq!(today.days_since_month(1), 10); // 2025-12-31
        assert_eq!(today.days_since_month(2), 41); // 2025-11-30
    }

    #[test]
    fn totals_and_averages_ignore_periods_without_records() {
        let history = History::parse("2026-01-04;1;10\n2026-01-02;3;20");
        let rows = history.last_days(date("2026-01-05"), Traffic { up: 100, down: 100 }, 0, 5);
        assert_eq!(total(&rows), Some(Traffic { up: 104, down: 130 }));
        assert_eq!(average(&rows[1..]), Some(Traffic { up: 2, down: 15 }));
        assert_eq!((total(&rows[4..]), average(&rows[4..])), (None, None));
    }

    #[test]
    fn months_are_compared_up_to_yesterday() {
        let history = History::parse("2026-02-01;1;2\n2026-02-28;3;4\n2026-03-01;10;20\n2026-03-29;30;40\n2026-03-30;7;7");
        let compare = |today| history.month_comparison(date(today));
        let march = compare("2026-03-30").unwrap();
        assert_eq!(march.label, "1–29 Mar vs. 1–28 Feb");
        assert_eq!((march.current, march.previous), (Traffic { up: 40, down: 60 }, Traffic { up: 4, down: 6 }));
        assert_eq!(compare("2026-03-02").unwrap().previous, Traffic { up: 1, down: 2 });
        assert_eq!(compare("2026-03-01"), None);
        assert_eq!(compare("2026-02-28"), None); // nothing recorded in January
    }

    #[test]
    fn months_add_up_and_include_today() {
        let history = History::parse("2025-11-30;100;100\n2025-12-01;1;2\n2025-12-31;3;4\n2026-01-01;5;6");
        let rows = history.last_months(date("2026-01-02"), Traffic { up: 10, down: 20 }, 0, 4);
        assert_eq!((rows[0].label.as_str(), rows[0].traffic), ("January 2026", Some(Traffic { up: 15, down: 26 })));
        assert_eq!(rows[1].short, "Dec");
        assert_eq!((rows[1].label.as_str(), rows[1].traffic), ("December 2025", Some(Traffic { up: 4, down: 6 })));
        assert_eq!(rows[2].traffic, Some(Traffic { up: 100, down: 100 }));
        assert_eq!(rows[3].traffic, None);
    }
}
