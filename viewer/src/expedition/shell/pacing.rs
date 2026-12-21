//! Timed window redraws. The player clock and the presentation deadline are independent.
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Playback {
    pub fps: Option<u16>,
    pub paused: bool,
}

#[derive(Default)]
pub(super) struct Pacer {
    previous: Option<Instant>,
    changed: bool,
    pub zero_size: bool,
    pub occluded: bool,
    pub suspended: bool,
}
#[derive(Debug, PartialEq)]
pub(super) enum Wake {
    Idle,
    At(Instant),
    Draw,
}

fn interval(rate: u16) -> Duration {
    Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(rate.max(1))))
}

impl Pacer {
    pub fn available(&self, active: bool) -> bool {
        active && !(self.zero_size || self.occluded || self.suspended)
    }
    pub fn invalidate(&mut self) {
        self.changed = true;
    }
    pub fn reset(&mut self) {
        self.previous = None;
        self.invalidate();
    }
    pub fn began(&mut self, now: Instant, state: Playback) {
        // Absorb small event-loop wakeup delays without replaying missed frames.
        let mut anchor = now;
        if let (Some(last), Some(rate)) = (self.previous, state.fps) {
            let span = interval(rate);
            let due = last + span;
            if due <= now && now - due <= (span / 8).min(Duration::from_millis(2)) {
                anchor = due;
            }
        }
        self.previous = Some(anchor);
        self.changed = false;
    }
    pub fn wake(&self, now: Instant, active: bool, state: Playback) -> Wake {
        if !self.available(active) {
            return Wake::Idle;
        }
        if let Some(start) = self.previous {
            if state.paused && !self.changed {
                return Wake::Idle;
            }
            if let Some(rate) = state.fps {
                let due = start + interval(rate);
                if now < due {
                    return Wake::At(due);
                }
            }
        }
        Wake::Draw
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deadlines_limit_input_bursts_without_catching_up_missed_presents() {
        let mut p = Pacer::default();
        let start = Instant::now();
        let normal = Playback {
            fps: Some(60),
            paused: false,
        };
        assert_eq!(p.wake(start, true, normal), Wake::Draw);
        p.began(start, normal);
        for i in 1..=16 {
            p.invalidate();
            assert_eq!(
                p.wake(start + Duration::from_millis(i), true, normal),
                Wake::At(start + Duration::from_nanos(16_666_667))
            );
        }
        let late = start + Duration::from_millis(85);
        assert_eq!(p.wake(late, true, normal), Wake::Draw);
        p.began(late, normal);
        assert!(matches!(p.wake(late, true, normal), Wake::At(_)));
        assert_eq!(
            p.wake(
                late,
                true,
                Playback {
                    fps: None,
                    ..normal
                }
            ),
            Wake::Draw
        );
    }
    #[test]
    fn small_timer_errors_do_not_accumulate_and_stalls_rebase_the_schedule() {
        let t = Instant::now();
        let mut p = Pacer::default();
        let state = Playback {
            fps: Some(60),
            paused: false,
        };
        p.began(t, state);
        let span = interval(60);
        for i in 1..=600 {
            let due = t + span * i;
            assert_eq!(
                p.wake(due - Duration::from_nanos(1), true, state),
                Wake::At(due)
            );
            p.began(due + Duration::from_micros(600), state);
        }
        let late = t + span * 640;
        p.began(late, state);
        assert_eq!(p.wake(late, true, state), Wake::At(late + span));
    }
    #[test]
    fn pause_hides_repeated_work_and_inactive_windows_cannot_schedule_frames() {
        let t = Instant::now();
        let mut p = Pacer::default();
        let still = Playback {
            fps: Some(60),
            paused: true,
        };
        p.began(t, still);
        let later = t + Duration::from_secs(1);
        assert_eq!(p.wake(later, true, still), Wake::Idle);
        p.invalidate();
        assert_eq!(p.wake(later, false, still), Wake::Idle);
        p.zero_size = true;
        assert_eq!(p.wake(later, true, still), Wake::Idle);
        p.zero_size = false;
        p.occluded = true;
        assert_eq!(p.wake(later, true, still), Wake::Idle);
        p.occluded = false;
        p.suspended = true;
        assert_eq!(p.wake(later, true, still), Wake::Idle);
        p.suspended = false;
        assert_eq!(p.wake(later, true, still), Wake::Draw);
        p.began(later, still);
        assert_eq!(p.wake(later, true, still), Wake::Idle);
        p.reset();
        assert_eq!(p.wake(later, true, still), Wake::Draw);
    }
}
