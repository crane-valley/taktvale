//! Timed window redraws. The player clock and the presentation deadline are independent.
use std::time::Instant;
use taktvale_shell::beat::Beat;

#[derive(Clone, Copy)]
pub struct Playback {
    pub fps: Option<u16>,
    pub paused: bool,
}

#[derive(Default)]
pub(super) struct Pacer {
    beat: Beat,
    drawn: bool,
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

impl Pacer {
    pub fn available(&self, active: bool) -> bool {
        active && !(self.zero_size || self.occluded || self.suspended)
    }
    pub fn invalidate(&mut self) {
        self.drawn = false;
    }
    pub fn reset(&mut self) {
        self.beat.reset();
        self.invalidate();
    }
    pub fn began(&mut self, now: Instant, state: Playback) {
        self.beat.began(now, state.fps);
        self.drawn = true;
    }
    pub fn wake(&self, now: Instant, active: bool, state: Playback) -> Wake {
        if !self.available(active) {
            return Wake::Idle;
        }
        if state.paused && self.drawn {
            return Wake::Idle;
        }
        match self.beat.due(state.fps) {
            Some(due) if now < due => Wake::At(due),
            _ => Wake::Draw,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
