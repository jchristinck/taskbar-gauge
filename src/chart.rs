//! Speed of the last five minutes, one sample per second.

use std::collections::VecDeque;

pub const SAMPLES: usize = 300;

const MB: f64 = 1024.0 * 1024.0;

/// Bytes per second
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Speed {
    pub up: f64,
    pub down: f64,
}

#[derive(Default)]
pub struct Samples(VecDeque<Speed>);

impl Samples {
    pub fn push(&mut self, speed: Speed) {
        self.0.push_front(speed);
        self.0.truncate(SAMPLES);
    }

    /// Newest first
    pub fn iter(&self) -> impl Iterator<Item = Speed> + '_ {
        self.0.iter().copied()
    }

    pub fn get(&self, seconds_ago: usize) -> Option<Speed> {
        self.0.get(seconds_ago).copied()
    }

    /// Upper end of the axis in MB/s: the next round number above the highest sample
    pub fn axis_max(&self) -> f64 {
        let highest = self.iter().map(|speed| speed.up + speed.down).fold(0.0, f64::max) / MB;
        let mut decade = 0.1;
        loop {
            for step in [1.0, 2.0, 5.0] {
                if highest <= decade * step {
                    return decade * step;
                }
            }
            decade *= 10.0;
        }
    }
}

/// Height of a value in pixels on an axis up to `axis_max` MB/s
pub fn height(bytes: f64, axis_max: f64, pixels: i32) -> i32 {
    (bytes / MB / axis_max * f64::from(pixels)).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_samples() {
        let mut samples = Samples::default();
        for number in 0..SAMPLES + 5 {
            samples.push(Speed { up: 0.0, down: number as f64 });
        }
        assert_eq!(samples.iter().count(), SAMPLES);
        assert_eq!(samples.get(0).unwrap().down, (SAMPLES + 4) as f64);
        assert_eq!(samples.get(SAMPLES), None);
    }

    #[test]
    fn axis_ends_at_a_round_number() {
        for (highest, expected) in [(0.0, 0.1), (0.15, 0.2), (0.9, 1.0), (13.0, 20.0), (112.0, 200.0)] {
            let mut samples = Samples::default();
            samples.push(Speed { up: 0.0, down: highest * MB });
            assert!((samples.axis_max() - expected).abs() < 1e-9, "{highest}");
        }
        assert_eq!(height(5.0 * MB, 10.0, 80), 40);
    }
}
