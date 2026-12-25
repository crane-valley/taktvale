//! Short non-musical transients for confirmed events. The mixer never runs on a server.
use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};
use taktvale_windows::sound::Output;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cue {
    Select,
    Step,
    Gather,
    Build,
    Impact,
    Warn,
    Finish,
}

fn samples(cue: Cue) -> Vec<i16> {
    use Cue::*;
    let (frames, hz, fall, grit, echo) = match cue {
        Select => (1_680, 1050., 0.15, 0.06, 0),
        Step => (3_240, 116., 0.24, 0.71, 0),
        Gather => (4_800, 525., 0.6, 0.42, 1120),
        Build => (7_680, 261., 0.39, 0.21, 2940),
        Impact => (6_240, 165., 0.7, 0.65, 620),
        Warn => (5_520, 315., 0.78, 0.17, 0),
        Finish => (11_520, 860., -0.35, 0.13, 2520),
    };
    let mut data = Vec::with_capacity(frames);
    let mut state = 0x2d2b79f5u32;
    let mut noise = 0.;
    let mut phase = 0.;
    for i in 0..frames {
        let t = i as f32 / (frames - 1) as f32;
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        noise += ((state as i32 as f32 / 2147483648.) - noise) * 0.38;
        phase += std::f32::consts::TAU * hz * (1. - fall * t) / 48000.;
        let envelope = (t * 48.).min(1.) * (1. - t).powi(3);
        let body = (phase.sin() + 0.26 * (phase * 2.38).sin()) * (1. - grit);
        let second = if echo > 0 && i >= echo {
            data[i - echo] as f32 * 0.42 * (1. - t)
        } else {
            0.
        };
        data.push(((noise * grit + body) * envelope * 6500. + second) as i16);
    }
    data
}

static BANK: LazyLock<[Vec<i16>; 7]> = LazyLock::new(|| {
    use Cue::*;
    [Select, Step, Gather, Build, Impact, Warn, Finish].map(samples)
});

#[derive(Default)]
pub(super) struct Effects {
    device: Option<Output>,
    retry: Option<Instant>,
    backoff: u64,
    last: Option<(Cue, Instant)>,
}

impl Effects {
    pub fn unavailable(&self) -> bool {
        self.device.as_ref().map_or(self.retry.is_some(), |d| {
            d.stopped() || !d.opened() && self.backoff > 0
        })
    }

    fn ready(&mut self, now: Instant) -> bool {
        if self.retry.is_some_and(|time| now < time) {
            return false;
        }
        self.retry = None;
        true
    }

    fn failed(&mut self, now: Instant) {
        if self.backoff == 0 {
            eprintln!("Sound output unavailable. Retrying on later cues.");
        }
        self.backoff = (self.backoff * 2).clamp(2, 60);
        self.retry = Some(now + Duration::from_secs(self.backoff));
    }

    pub fn play(&mut self, cue: Cue, volume: u8) {
        let now = Instant::now();
        if volume == 0 || !self.ready(now) {
            return;
        }
        let interval = Duration::from_millis(if cue == Cue::Step { 160 } else { 40 });
        if self
            .last
            .is_some_and(|(last, t)| last == cue && now.duration_since(t) < interval)
        {
            return;
        }
        self.last = Some((cue, now));
        if self.device.is_none() {
            self.device = Output::start().ok();
        }
        if let Some(device) = &self.device {
            let sent = device.play(&BANK[cue as usize], volume);
            if device.opened() {
                self.backoff = 0;
            }
            if sent {
                return;
            }
        }
        self.device = None;
        self.failed(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_device_retries_only_after_a_cooldown() {
        let now = Instant::now();
        let mut effects = Effects::default();
        for seconds in [2, 4, 8, 16, 32, 60, 60, 60] {
            effects.failed(now);
            assert!(effects.unavailable());
            assert!(!effects.ready(now + Duration::from_secs(seconds - 1)));
            assert!(effects.ready(now + Duration::from_secs(seconds)));
        }
    }

    #[test]
    fn clips_are_distinct_short_and_do_not_clip() {
        for (i, data) in BANK.iter().enumerate() {
            assert!(data.len() <= 12_000);
            assert_eq!(data[0], 0);
            assert_eq!(*data.last().unwrap(), 0);
            let peak = data.iter().map(|s| s.unsigned_abs()).max().unwrap();
            assert!((600..12_000).contains(&peak));
            assert!(!BANK[..i].contains(data));
        }
        let mut output = Effects::default();
        output.play(Cue::Impact, 0);
        assert!(output.device.is_none());
    }
}
