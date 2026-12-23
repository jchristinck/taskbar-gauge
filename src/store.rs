//! Today's traffic and the position, stored as one line of text: date;up;down;offset;load;unit
//! When the day changes, the finished day moves to the history (history.rs).

use std::fs;
use std::path::{Path, PathBuf};

use crate::history::{Comparison, Date, History, Row, Traffic};
use crate::widget::SpeedUnit;

#[derive(Debug, Default, PartialEq)]
pub struct Store {
    day: Date,
    pub today: Traffic,
    /// Distance between the display and the notification area in pixels
    pub offset: i32,
    /// Whether the display shows the bars for CPU and RAM
    pub show_load: bool,
    pub unit: SpeedUnit,
    /// Name of the file that could not be written at the last attempt
    pub unsaved: Option<String>,
    history: History,
}

impl Store {
    /// A missing or unreadable file means: start at 0.
    pub fn load() -> Self {
        let text = fs::read_to_string(state_path()).unwrap_or_default();
        Self::parse(&text, Date::today(), History::load(&history_path()))
    }

    fn parse(text: &str, today: Date, history: History) -> Self {
        let parts: Vec<&str> = text.trim().split(';').collect();
        let number = |i: usize| parts.get(i).and_then(|part| part.parse::<u64>().ok()).unwrap_or(0);
        let mut store = Self {
            day: Date::parse(parts[0]).unwrap_or(today),
            today: Traffic { up: number(1), down: number(2) },
            offset: i32::try_from(number(3)).unwrap_or(0),
            show_load: parts.get(4) != Some(&"0"),
            unit: if parts.get(5) == Some(&"1") { SpeedUnit::Megabits } else { SpeedUnit::Megabytes },
            unsaved: None,
            history,
        };
        store.change_day(today);
        store
    }

    pub fn add(&mut self, up: u64, down: u64) {
        self.change_day(Date::today());
        self.today += Traffic { up, down };
    }

    fn change_day(&mut self, today: Date) {
        if self.day != today {
            self.history.insert(self.day, self.today);
            self.day = today;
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
        } else if !replace_file(state, &self.to_line()) {
            Some(state)
        } else {
            None
        };
        self.unsaved = failed.map(|path| path.file_name().unwrap_or_default().to_string_lossy().into_owned());
    }

    fn to_line(&self) -> String {
        let (load, unit) = (u8::from(self.show_load), u8::from(self.unit == SpeedUnit::Megabits));
        format!("{};{};{};{};{load};{unit}", self.day, self.today.up, self.today.down, self.offset)
    }
}

/// Writes a complete temporary file first and then swaps it in, so the file is never left half-written.
pub fn replace_file(path: &Path, text: &str) -> bool {
    let temp = path.with_extension("tmp");
    fs::write(&temp, text).and_then(|()| fs::rename(&temp, path)).is_ok()
}

fn state_path() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_extension("txt")
}

fn history_path() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("taskbar-gauge-history.csv")
}

#[cfg(test)]
mod tests {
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
        assert_eq!(store.to_line(), "2026-01-02;5;7;30;1;0"); // the last two fields are optional
        let changed = parse("2026-01-02;5;7;30;0;1", "2026-01-02");
        assert_eq!((changed.show_load, changed.unit), (false, SpeedUnit::Megabits));
        assert_eq!(changed.to_line(), "2026-01-02;5;7;30;0;1");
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
        assert_eq!(fs::read_to_string(&state).unwrap(), "2026-01-03;0;0;30;1;0");
        assert!(fs::read_to_string(&history).unwrap().contains("2026-01-02;5;7"));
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
