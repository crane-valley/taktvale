use super::{Status, Stream};
use std::{
    io,
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    time::{Duration, Instant},
};

const VOICES: usize = 8;
const FRESH: Duration = Duration::from_millis(80);

struct Clip {
    samples: &'static [i16],
    gain: f32,
    queued: Instant,
}

/// Short clips on a stream of their own, eight at once.
pub struct Clips {
    stream: Stream,
    queue: SyncSender<Clip>,
}

impl Clips {
    pub fn start() -> io::Result<Self> {
        let (queue, clips) = sync_channel(VOICES);
        let mut mixer = Mixer::new(clips);
        let stream = Stream::start(move |out| mixer.mix(out, Instant::now()))?;
        Ok(Self { stream, queue })
    }

    /// Queues mono samples at [`RATE`](super::RATE), `level` in percent, and
    /// never waits. False means that the queue is full. A clip is also dropped
    /// while eight others play, and when an output that opens keeps it waiting
    /// for more than 80 ms. Without any output it plays unheard.
    pub fn play(&self, samples: &'static [i16], level: u8) -> bool {
        let clip = Clip {
            samples,
            gain: f32::from(level) / 100. / 32768.,
            queued: Instant::now(),
        };
        self.queue.try_send(clip).is_ok()
    }

    pub fn status(&self) -> Status {
        self.stream.status()
    }
}

struct Mixer {
    clips: Receiver<Clip>,
    playing: Vec<Clip>,
}

impl Mixer {
    fn new(clips: Receiver<Clip>) -> Self {
        Self {
            clips,
            playing: Vec::with_capacity(VOICES),
        }
    }

    fn mix(&mut self, out: &mut [[f32; 2]], now: Instant) {
        for clip in self.clips.try_iter().take(VOICES) {
            let fresh = now.saturating_duration_since(clip.queued) <= FRESH;
            if fresh && self.playing.len() < VOICES {
                self.playing.push(clip)
            }
        }
        self.playing.retain_mut(|clip| {
            let (now, later) = clip.samples.split_at(clip.samples.len().min(out.len()));
            for (frame, &sample) in out.iter_mut().zip(now) {
                *frame = frame.map(|v| v + f32::from(sample) * clip.gain)
            }
            clip.samples = later;
            !later.is_empty()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_add_up_and_go_on_in_the_next_part() {
        static LOUD: [i16; 3] = [16384; 3];
        static SOFT: [i16; 1] = [-16384];
        let (queue, clips) = sync_channel(VOICES);
        let (mut mixer, now) = (Mixer::new(clips), Instant::now());
        let send = |samples: &'static [i16], level: f32| {
            let gain = level / 32768.;
            let queued = now;
            queue.try_send(Clip {
                samples,
                gain,
                queued,
            })
        };
        send(&LOUD, 1.).unwrap();
        send(&SOFT, 0.5).unwrap();
        let mut out = [[0.; 2]; 2];
        mixer.mix(&mut out, now);
        assert_eq!(out, [[0.25; 2], [0.5; 2]]);
        let mut out = [[0.; 2]; 2];
        mixer.mix(&mut out, now);
        assert_eq!(out, [[0.5; 2], [0.; 2]]);
        assert!(mixer.playing.is_empty());
    }

    #[test]
    fn a_burst_and_a_late_clip_are_dropped() {
        static CLIP: [i16; 4] = [1; 4];
        let (queue, clips) = sync_channel(VOICES);
        let (mut mixer, now) = (Mixer::new(clips), Instant::now());
        let clip = || Clip {
            samples: &CLIP,
            gain: 1.,
            queued: now,
        };
        let mut out = [[0.; 2]; 1];
        for _ in 0..VOICES {
            assert!(queue.try_send(clip()).is_ok())
        }
        assert!(queue.try_send(clip()).is_err());
        mixer.mix(&mut out, now);
        assert!(queue.try_send(clip()).is_ok());
        mixer.mix(&mut out, now);
        assert_eq!((out, mixer.playing.len()), ([[16.; 2]], VOICES));
        mixer.playing.clear();
        assert!(queue.try_send(clip()).is_ok());
        mixer.mix(&mut out, now + FRESH + Duration::from_millis(1));
        assert!(mixer.playing.is_empty());
    }
}
