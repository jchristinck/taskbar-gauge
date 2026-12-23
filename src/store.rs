//! Today's traffic and the position, stored as one line of text: date;up;down;offset;load;unit;peak up;peak down
//! When the day changes, the finished day moves to the history (history.rs).

use std::path::{Path, PathBuf};

use crate::chart::Speed;
use crate::files::{keep_as_backup, read_file, replace_file};
use crate::history::{Comparison, Date, History, Row, Traffic};
use crate::widget::SpeedUnit;

#[derive(Debug, Default, PartialEq)]
pub struct Store {
    day: Date,
    pub today: Traffic,
    /// Highest speeds of today, upload and download separately
    pub peak: Speed,
    /// Distance between the display and the notification area in pixels
    pub offset: i32,
    /// Whether the display shows the bars for CPU and RAM
    pub show_load: bool,
    pub unit: SpeedUnit,
    /// Name of the file that could not be written at the last attempt
    pub unsaved: Option<String>,
    /// The state file could not be read. It is kept as a backup before a new one is written.
    damaged: bool,
    history: History,
}

impl Store {
    pub fn load() -> Self {
        Self::load_from(&state_path(), &history_path(), Date::today())
    }

    /// A missing or unreadable file means: start at 0.
    fn load_from(state: &Path, history: &Path, today: Date) -> Self {
        let text = read_file(state);
        let mut store = Self::parse(text.as_deref().unwrap_or_default(), today, History::load(history));
        store.damaged |= text.is_err();
        store
    }

    fn parse(text: &str, today: Date, history: History) -> Self {
        let parts: Vec<&str> = text.trim().split(';').collect();
        let number = |i: usize| parts.get(i).and_then(|part| part.parse::<u64>().ok()).unwrap_or(0);
        let is_number = |i: usize| parts.get(i).is_some_and(|part| part.parse::<u64>().is_ok());
        let day = Date::parse(parts[0]);
        let mut store = Self {
            day: day.unwrap_or(today),
            today: Traffic { up: number(1), down: number(2) },
            peak: Speed { up: number(6) as f64, down: number(7) as f64 },
            offset: i32::try_from(number(3)).unwrap_or(0),
            show_load: parts.get(4) != Some(&"0"),
            unit: if parts.get(5) == Some(&"1") { SpeedUnit::Megabits } else { SpeedUnit::Megabytes },
            unsaved: None,
            damaged: !text.trim().is_empty() && !(day.is_some() && is_number(1) && is_number(2)),
            history,
        };
        store.change_day(today);
        store
    }

    pub fn add(&mut self, up: u64, down: u64) {
        self.change_day(Date::today());
        self.today += Traffic { up, down };
    }

    /// Records the speed of the last `seconds`. Shorter periods than usual follow a delayed
    /// timer call and would exaggerate the speed.
    pub fn add_speed(&mut self, speed: Speed, seconds: f64) {
        if seconds >= 0.9 {
            self.peak = Speed { up: self.peak.up.max(speed.up), down: self.peak.down.max(speed.down) };
        }
    }

    fn change_day(&mut self, today: Date) {
        if self.day != today {
            self.history.insert(self.day, self.today);
            self.day = today;
            self.peak = Speed::default();
            // The new day only has a value already if the clock was set back.
            self.today = self.history.get(today).unwrap_or_default();
        }
    }

    pub fn last_days(&self, skip: i64, count: i64) -> Vec<Row> {
        self.history.last_days(self.day, self.today, skip, count)
    }

    pub fn last_months(&self, skip: i64, count: i64) -> Vec<Row> {
        self.history.last_months(self.day, self.today, skip, count)
    }

    pub fn month_comparison(&self) -> Option<Comparison> {
        self.history.month_comparison(self.day)
    }

    /// Number of days and months from the oldest record up to today
    pub fn span(&self) -> (i64, i64) {
        self.history.span(self.day)
    }

    pub fn days_since_month(&self, months_back: i64) -> i64 {
        self.day.days_since_month(months_back)
    }

    pub fn save(&mut self) {
        self.save_to(&state_path(), &history_path());
    }

    fn save_to(&mut self, state: &Path, history: &Path) {
        // Save the history first: until then the finished day is still in the old state file.
        let failed = if !self.history.save(history) {
            Some(history)
        } else if (self.damaged && !keep_as_backup(state)) || !replace_file(state, &self.to_line()) {
            Some(state)
        } else {
            self.damaged = false;
            None
        };
        self.unsaved = failed.map(|path| path.file_name().unwrap_or_default().to_string_lossy().into_owned());
    }

    fn to_line(&self) -> String {
        let (load, unit) = (u8::from(self.show_load), u8::from(self.unit == SpeedUnit::Megabits));
        let (peak_up, peak_down) = (self.peak.up.round() as u64, self.peak.down.round() as u64);
        format!("{};{};{};{};{load};{unit};{peak_up};{peak_down}", self.day, self.today.up, self.today.down, self.offset)
    }
}

fn state_path() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_extension("txt")
}

fn history_path() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("taskbar-gauge-history.csv")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn date(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    fn parse(text: &str, today: &str) -> Store {
        Store::parse(text, date(today), History::default())
    }

    #[test]
    fn saves_and_loads_the_same_day() {
        let store = parse("2026-01-02;5;7;30", "2026-01-02");
        assert_eq!((store.today, store.offset), (Traffic { up: 5, down: 7 }, 30));
        assert_eq!(store.to_line(), "2026-01-02;5;7;30;1;0;0;0"); // the last four fields are optional
        let changed = parse("2026-01-02;5;7;30;0;1;8;9", "2026-01-02");
        assert_eq!((changed.show_load, changed.unit), (false, SpeedUnit::Megabits));
        assert_eq!(changed.to_line(), "2026-01-02;5;7;30;0;1;8;9");
        assert_eq!(store.history, History::default());
    }

    #[test]
    fn new_day_moves_traffic_to_history_and_keeps_position() {
        let mut store = parse("2026-01-02;5;7;30", "2026-01-03");
        assert_eq!((store.today, store.offset), (Traffic::default(), 30));
        assert_eq!(store.history.get(date("2026-01-02")), Some(Traffic { up: 5, down: 7 }));
        store.today += Traffic { up: 1, down: 2 };
        store.change_day(date("2026-01-04"));
        assert_eq!(store.today, Traffic::default());
        assert_eq!(store.history.get(date("2026-01-03")), Some(Traffic { up: 1, down: 2 }));
        // Clock set back: continue counting on the known day
        store.change_day(date("2026-01-03"));
        assert_eq!(store.today, Traffic { up: 1, down: 2 });
    }

    #[test]
    fn failed_saving_is_reported_until_it_works() {
        let folder = std::env::temp_dir().join(format!("taskbar-gauge-save-test-{}", std::process::id()));
        let (state, history) = (folder.join("state.txt"), folder.join("history.csv"));
        let mut store = parse("2026-01-02;5;7;30", "2026-01-02");
        store.save_to(&state, &history); // the folder does not exist yet
        assert_eq!(store.unsaved.as_deref(), Some("state.txt"));
        store.change_day(date("2026-01-03"));
        store.save_to(&state, &history);
        assert_eq!(store.unsaved.as_deref(), Some("history.csv"));

        fs::create_dir_all(&folder).unwrap();
        store.save_to(&state, &history);
        assert_eq!(store.unsaved, None);
        assert_eq!(fs::read_to_string(&state).unwrap(), "2026-01-03;0;0;30;1;0;0;0");
        assert!(fs::read_to_string(&history).unwrap().contains("2026-01-02;5;7"));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn peak_keeps_the_highest_speeds_of_the_day() {
        let mut store = parse("2026-01-02;5;7;30;1;0;100;200", "2026-01-02");
        store.add_speed(Speed { up: 150.0, down: 50.0 }, 1.0);
        store.add_speed(Speed { up: 900.0, down: 900.0 }, 0.3); // too short to be reliable
        assert_eq!(store.peak, Speed { up: 150.0, down: 200.0 });
        store.change_day(date("2026-01-03"));
        assert_eq!(store.peak, Speed::default());
    }

    #[test]
    fn unreadable_state_is_kept_as_a_backup() {
        let folder = std::env::temp_dir().join(format!("taskbar-gauge-state-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (state, history) = (folder.join("state.txt"), folder.join("history.csv"));
        let contents: [&[u8]; 2] = [b"2026-01-02;x;7;30", b"\xff\xfe\x00"];
        for (number, content) in contents.iter().enumerate() {
            fs::write(&state, content).unwrap();
            let mut store = Store::load_from(&state, &history, date("2026-01-02"));
            store.save_to(&state, &history);
            store.save_to(&state, &history); // only one backup
            assert_eq!(store.unsaved, None);
            assert_eq!(fs::read(folder.join(format!("state-backup-{}.txt", number + 1))).unwrap(), *content);
        }
        let mut store = Store::load_from(&state, &history, date("2026-01-02"));
        store.save_to(&state, &history);
        assert!(!folder.join("state-backup-3.txt").exists()); // an intact file needs no backup
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn broken_file_starts_at_zero() {
        for text in ["", "nonsense", "2026-01-02;x;-1;99999999999"] {
            let store = parse(text, "2026-01-02");
            assert_eq!((store.today, store.offset), (Traffic::default(), 0));
            assert_eq!(store.history, History::default());
        }
    }
}
