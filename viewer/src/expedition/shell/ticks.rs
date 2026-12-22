//! Fractional turn clock shared by the native stage windows.
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Clock {
    last: Option<Instant>,
    fraction: u64,
}

impl Clock {
    pub fn reset(&mut self) {
        self.last = None;
    }
    pub fn turns(&mut self, now: Instant, rate: u16) -> u32 {
        let Some(previous) = self.last.replace(now) else {
            return 0;
        };
        // Ignore the long gap of a debugger stop. A slow display still
        // executes every accepted turn in order, up to 1.25 s for even the lowest FPS cap.
        let dt = now
            .saturating_duration_since(previous)
            .min(Duration::from_millis(1250));
        self.fraction += dt.as_nanos() as u64 * u64::from(rate);
        let turns = self.fraction / 1_000_000_000;
        self.fraction %= 1_000_000_000;
        turns as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_carry_fraction_across_frames_and_drop_idle_time() {
        let start = Instant::now();
        for frames in [10, 30, 60, 120] {
            let mut c = Clock::default();
            let mut count = 0;
            for i in 0..=frames {
                count += c.turns(start + Duration::from_nanos(i * 1_000_000_000 / frames), 15);
            }
            assert_eq!(count, 15);
            c.reset();
            assert_eq!(c.turns(start + Duration::from_secs(100), 15), 0);
            assert_eq!(c.turns(start + Duration::from_secs(200), 15), 18);
            assert_eq!(c.turns(start + Duration::from_millis(200020), 15), 1);
        }
    }
}
