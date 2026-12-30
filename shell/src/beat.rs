use std::time::{Duration, Instant};

/// Says when the next frame is due under a limit of frames in a second. Small
/// delays do not add up, and after a long one the beat starts anew.
#[derive(Clone, Copy, Debug, Default)]
pub struct Beat {
    last: Option<Instant>,
}

fn interval(rate: u16) -> Duration {
    Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(rate.max(1))))
}

impl Beat {
    /// `None` means at once.
    pub fn due(&self, rate: Option<u16>) -> Option<Instant> {
        Some(self.last? + interval(rate?))
    }
    pub fn began(&mut self, now: Instant, rate: Option<u16>) {
        let mut anchor = now;
        if let (Some(due), Some(rate)) = (self.due(rate), rate) {
            let small = (interval(rate) / 8).min(Duration::from_millis(2));
            if due <= now && now - due <= small {
                anchor = due;
            }
        }
        self.last = Some(anchor);
    }
    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_timer_errors_do_not_accumulate_and_stalls_rebase_the_schedule() {
        let t = Instant::now();
        let mut beat = Beat::default();
        let rate = Some(60);
        assert_eq!(beat.due(rate), None);
        beat.began(t, rate);
        let span = interval(60);
        for i in 1..=600 {
            let due = t + span * i;
            assert_eq!(beat.due(rate), Some(due));
            beat.began(due + Duration::from_micros(600), rate);
        }
        let late = t + span * 640;
        beat.began(late, rate);
        assert_eq!(beat.due(rate), Some(late + span));
        assert_eq!(beat.due(None), None);
        beat.reset();
        assert_eq!(beat.due(rate), None);
    }
}
