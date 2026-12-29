//! Speed of the last five minutes, one column per second.

use std::collections::VecDeque;

use crate::widget::SpeedUnit;

pub const SAMPLES: usize = 300;

/// Longer pauses, such as standby, become a gap. Shorter ones show the average speed.
const LONGEST_PAUSE: f64 = 5.0;

/// Bytes per second
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Speed {
    pub up: f64,
    pub down: f64,
}

#[derive(Default)]
pub struct Samples {
    /// Newest first, `None` is a gap
    columns: VecDeque<Option<Speed>>,
    /// Time that is not shown yet, or shown too early if negative
    rest: f64,
}

impl Samples {
    /// `seconds`: time since the previous call. The timer is not exact, so once in a while
    /// a call adds no column or two.
    pub fn push(&mut self, speed: Speed, seconds: f64) {
        let column = (seconds <= LONGEST_PAUSE).then_some(speed);
        self.rest += seconds;
        let count = self.rest.round();
        self.rest -= count;
        for _ in 0..(count as usize).min(SAMPLES) {
            self.columns.push_front(column);
        }
        self.columns.truncate(SAMPLES);
    }

    /// Newest first
    pub fn iter(&self) -> impl Iterator<Item = Option<Speed>> + '_ {
        self.columns.iter().copied()
    }

    /// `None` before the program started, `Some(None)` in a gap
    pub fn get(&self, seconds_ago: usize) -> Option<Option<Speed>> {
        self.columns.get(seconds_ago).copied()
    }

    /// Upper end of the axis in the given unit: the next round number above the highest sample
    pub fn axis_max(&self, unit: SpeedUnit) -> f64 {
        round_up(self.iter().flatten().map(|speed| unit.convert(speed.up + speed.down)).fold(0.0, f64::max))
    }
}

/// The next number of the kind 0.1, 0.2, 0.3, 0.4, 0.5, 1, 2, 3, ...
pub fn round_up(value: f64) -> f64 {
    let mut decade = 0.1;
    loop {
        for step in [1.0, 2.0, 3.0, 4.0, 5.0] {
            if value <= decade * step {
                return decade * step;
            }
        }
        decade *= 10.0;
    }
}

/// Text next to a line of the axis
pub fn axis_label(value: f64, unit: &str) -> String {
    if value == 0.0 { "0".to_string() } else { format!("{} {unit}", (value * 100.0).round() / 100.0) }
}

/// Height of a value in pixels on an axis up to `axis_max`
pub fn height(value: f64, axis_max: f64, pixels: i32) -> i32 {
    (value / axis_max * f64::from(pixels)).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: f64 = 1024.0 * 1024.0;

    #[test]
    fn keeps_the_newest_samples() {
        let mut samples = Samples::default();
        for number in 0..SAMPLES + 5 {
            samples.push(Speed { up: 0.0, down: number as f64 }, 1.0);
        }
        assert_eq!(samples.iter().count(), SAMPLES);
        assert_eq!(samples.get(0).unwrap().unwrap().down, (SAMPLES + 4) as f64);
        assert_eq!(samples.get(SAMPLES), None);
    }

    #[test]
    fn standby_leaves_a_gap_and_the_time_stays_exact() {
        let speed = Speed { up: 1.0, down: 1.0 };
        let mut samples = Samples::default();
        samples.push(speed, 1.0);
        samples.push(speed, 3.0);
        samples.push(speed, 60.0);
        samples.push(speed, 1.0);
        assert_eq!(samples.iter().count(), 65);
        assert_eq!(samples.iter().filter(Option::is_none).count(), 60);
        assert_eq!((samples.get(0), samples.get(1), samples.get(61)), (Some(Some(speed)), Some(None), Some(Some(speed))));
        samples.push(speed, 100_000.0);
        assert!(samples.iter().all(|column| column.is_none()));

        let mut late = Samples::default();
        (0..100).for_each(|_| late.push(speed, 1.016));
        assert_eq!(late.iter().count(), 102);
    }

    #[test]
    fn axis_ends_at_a_round_number() {
        for (highest, expected) in [(0.0, 0.1), (0.15, 0.2), (0.9, 1.0), (13.0, 20.0), (26.0, 30.0), (301.0, 400.0)] {
            let mut samples = Samples::default();
            samples.push(Speed { up: 0.0, down: highest * MB }, 1.0);
            assert!((samples.axis_max(SpeedUnit::Megabytes) - expected).abs() < 1e-9, "{highest}");
        }
        assert_eq!(height(5.0, 10.0, 80), 40);
        assert_eq!([0.0, 0.05, 2.5, 200.0].map(|value| axis_label(value, "GB")), ["0", "0.05 GB", "2.5 GB", "200 GB"]);
    }
}
