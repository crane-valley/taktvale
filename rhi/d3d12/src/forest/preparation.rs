//! Overlap device discovery with site setup and ordered PSO work with uploads.
use super::{Platform, Upload, Variant, batch, library, pipeline::Pipeline};
use crate::{Options, Validation, startup::Worker};
use anyhow::{Result, anyhow};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

/// A single speculative hardware open. The owner creates the queue and window resources.
pub struct DeviceStart(Mutex<Option<Worker<(Platform, Duration)>>>);

impl DeviceStart {
    pub fn start(validation: Option<Validation>) -> Option<Self> {
        Self::begin(validation, false)
    }

    /// Generating a layout from source leaves a longer CPU interval to overlap.
    pub fn during_layout(validation: Option<Validation>) -> Option<Self> {
        Self::begin(validation, true)
    }

    fn eligible(validation: Option<Validation>, layout: bool, budget: usize) -> bool {
        validation == Some(Validation::Off) && budget >= if layout { 8 } else { 12 }
    }

    fn begin(validation: Option<Validation>, layout: bool) -> Option<Self> {
        if !Self::eligible(validation, layout, batch::startup_parallelism()) {
            return None;
        }
        let worker = Worker::start("forest-device", |_| {
            let start = Instant::now();
            let platform = Platform::open(Options {
                validation: Validation::Off,
                ..Default::default()
            })?;
            Ok((platform, start.elapsed()))
        })?;
        Some(Self(Mutex::new(Some(worker))))
    }

    fn take(&self, validation: Validation) -> Result<Option<(Platform, Duration)>> {
        let pending = self
            .0
            .lock()
            .map_err(|_| anyhow!("Poisoned device start"))?
            .take();
        pending
            .filter(|_| validation == Validation::Off)
            .map(Worker::join)
            .transpose()
    }

    pub fn upload(
        early: Option<&Self>,
        validation: Validation,
    ) -> Result<(Upload, Option<Duration>)> {
        if let Some(device) = early
            && let Some((platform, elapsed)) = device.take(validation)?
        {
            return Ok((Upload::from_platform(platform)?, Some(elapsed)));
        }
        Ok((
            Upload::new(Options {
                validation,
                ..Default::default()
            })?,
            None,
        ))
    }
}

struct Built {
    cache: library::Cache,
    programs: Vec<Pipeline>,
    accumulate: Option<Pipeline>,
    build_us: u64,
}

enum Work {
    Local(library::Cache),
    Background(Worker<Built>),
}

pub(super) struct Preparation {
    variant: Variant,
    work: Work,
    launch_us: u64,
}

pub(super) struct Ready {
    pub programs: Vec<Pipeline>,
    pub accumulate: Option<Pipeline>,
    pub report: library::Report,
    pub launch_us: u64,
    pub build_us: u64,
    pub join_us: Option<u64>,
}

fn overlap_budget(full: bool, spare: usize, limit: usize) -> usize {
    spare.min(limit).min(if full { 3 } else { 4 })
}

impl Preparation {
    pub(super) fn start(platform: &Platform, variant: Variant, spare: usize) -> Option<Self> {
        let threads = overlap_budget(variant.full, spare, batch::limit());
        if threads < 2 {
            return None;
        }
        let start = Instant::now();
        let cache = library::Cache::open(platform, variant);
        Some(Self::launch(platform, variant, threads, cache, start))
    }

    pub(super) fn launch(
        platform: &Platform,
        variant: Variant,
        threads: usize,
        cache: library::Cache,
        start: Instant,
    ) -> Self {
        let work = if cache.can_overlap() {
            // Move the library and its backing bytes together. A hit still has one
            // reader in slot order, even if a later name fails and needs repair.
            let device = platform.device.clone();
            // Transfer ownership only after spawning so a failed start can keep
            // the open library and its original timing on the owner.
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            let worker = Worker::start("forest-pso-0", move |cancel| {
                let mut cache = receive.recv()?;
                let build = Instant::now();
                let (programs, accumulate) =
                    batch::build(&device, variant, &mut cache, threads, cancel)?;
                Ok(Built {
                    cache,
                    programs,
                    accumulate,
                    build_us: build.elapsed().as_micros() as u64,
                })
            });
            match worker {
                Some(worker) => match send.send(cache) {
                    Ok(()) => Work::Background(worker),
                    Err(err) => Work::Local(err.0),
                },
                None => Work::Local(cache),
            }
        } else {
            Work::Local(cache)
        };
        Self {
            variant,
            work,
            launch_us: start.elapsed().as_micros() as u64,
        }
    }

    #[cfg(test)]
    pub(super) fn join_unclaimed(self) -> Result<library::Cache> {
        let Work::Background(worker) = self.work else {
            anyhow::bail!("Expected pipeline worker");
        };
        Ok(worker.join()?.cache)
    }

    pub(super) fn finish(
        early: Option<Self>,
        platform: &Platform,
        variant: Variant,
    ) -> Result<Ready> {
        // A changed hint discards the batch, but the owner already paid to launch it.
        let launch_us = early.as_ref().map_or(0, |p| p.launch_us);
        let work = match early.filter(|p| p.variant == variant) {
            Some(p) => p.work,
            None => Work::Local(library::Cache::open(platform, variant)),
        };
        let start = Instant::now();
        let (built, join_us) = match work {
            Work::Background(worker) => (worker.join()?, Some(start.elapsed().as_micros() as u64)),
            Work::Local(mut cache) => {
                let (programs, accumulate) =
                    batch::pipelines(&platform.device, variant, &mut cache)?;
                (
                    Built {
                        cache,
                        programs,
                        accumulate,
                        build_us: start.elapsed().as_micros() as u64,
                    },
                    None,
                )
            }
        };
        Ok(Ready {
            programs: built.programs,
            accumulate: built.accumulate,
            report: built.cache.finish(),
            launch_us,
            build_us: built.build_us,
            join_us,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn only_layout_generation_uses_the_smaller_device_budget() {
        let hardware = Some(Validation::Off);
        for budget in 0..=20 {
            assert_eq!(DeviceStart::eligible(hardware, true, budget), budget >= 8);
            assert_eq!(DeviceStart::eligible(hardware, false, budget), budget >= 12);
        }
    }

    #[test]
    fn inspection_and_validation_skip_device_work_and_a_changed_hint_joins_it() -> Result<()> {
        for mode in [None, Some(Validation::Debug), Some(Validation::Gpu)] {
            assert!(DeviceStart::start(mode).is_none());
            assert!(DeviceStart::during_layout(mode).is_none());
        }
        let (sent, received) = mpsc::channel::<()>();
        let worker = Worker::start("test", move |_| {
            drop(sent);
            Err(anyhow!("obsolete device"))
        })
        .unwrap();
        let device = DeviceStart(Mutex::new(Some(worker)));
        assert!(device.take(Validation::Debug)?.is_none());
        assert_eq!(received.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert!(device.take(Validation::Off)?.is_none());
        Ok(())
    }

    #[test]
    fn overlapping_work_respects_spare_capacity_and_user_limits() {
        assert_eq!(overlap_budget(true, 12, 6), 3);
        assert_eq!(overlap_budget(false, 12, 6), 4);
        assert_eq!(overlap_budget(false, 2, 6), 2);
        assert_eq!(overlap_budget(true, 6, 1), 1);
        assert_eq!(overlap_budget(false, 0, 6), 0);
    }
}
