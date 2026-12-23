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
        self.advance(now, rate).0
    }

    pub fn advance(&mut self, now: Instant, rate: u16) -> (u32, f32) {
        let turns = self.accumulate(now, rate);
        // The final nanoseconds can round up to a whole turn in f32.
        let fraction = (self.fraction as f32 / 1_000_000_000.).min(1_f32.next_down());
        (turns, fraction)
    }

    fn accumulate(&mut self, now: Instant, rate: u16) -> u32 {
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
    fn interpolation_reads_the_same_remainder_after_a_pause() {
        let t = Instant::now();
        let mut clock = Clock::default();
        assert_eq!(clock.advance(t, 8), (0, 0.));
        assert_eq!(clock.advance(t + Duration::from_millis(375), 8), (3, 0.));
        assert_eq!(clock.advance(t + Duration::from_millis(500), 8), (1, 0.));
        assert_eq!(
            clock.advance(t + Duration::from_micros(562_500), 8),
            (0, 0.5)
        );
        clock.reset();
        assert_eq!(clock.advance(t + Duration::from_secs(10), 8), (0, 0.5));
    }

    #[test]
    fn the_last_nanosecond_does_not_publish_the_next_boundary() {
        let t = Instant::now();
        let mut clock = Clock::default();
        clock.advance(t, 1);
        let (turns, mix) = clock.advance(t + Duration::from_nanos(999_999_999), 1);
        assert_eq!(turns, 0);
        assert!(mix > 0.99 && mix < 1.);
        assert_eq!(clock.advance(t + Duration::from_secs(1), 1), (1, 0.));
    }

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
