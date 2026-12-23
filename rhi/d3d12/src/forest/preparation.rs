//! Start cold PSO creation while the owner prepares and transfers materials.
use super::{Platform, Variant, batch, library, pipeline::Pipeline};
use anyhow::{Result, anyhow};
use std::{
    thread::{self, JoinHandle},
    time::Instant,
};

// A failed upload must not leave driver work running after the device owner exits.
struct Worker<T>(Option<JoinHandle<Result<T>>>);

impl<T: Send + 'static> Worker<T> {
    fn start(build: impl FnOnce() -> Result<T> + Send + 'static) -> Option<Self> {
        thread::Builder::new()
            .name("forest-pso-0".into())
            .stack_size(4 << 20)
            .spawn(build)
            .ok()
            .map(|handle| Self(Some(handle)))
    }

    fn join(mut self) -> Result<T> {
        self.0
            .take()
            .expect("PSO worker")
            .join()
            .map_err(|_| anyhow!("Forest pipeline preparation panicked"))?
    }
}

impl<T> Drop for Worker<T> {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            let _ = handle.join();
        }
    }
}

pub(super) struct Preparation {
    variant: Variant,
    worker: Option<Worker<(batch::Cold, u64)>>,
    cache: library::Cache,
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

impl Preparation {
    pub(super) fn start(platform: &Platform, variant: Variant, spare: usize) -> Option<Self> {
        let threads = spare.min(batch::limit());
        if threads < 2 {
            return None;
        }
        let start = Instant::now();
        let cache = library::Cache::open(platform, variant);
        // Only an empty, supported slot is independent of library load order.
        let worker = if cache.is_miss() {
            let device = platform.device.clone();
            Worker::start(move || {
                let build = Instant::now();
                let cold = batch::cold(&device, variant, threads)?;
                Ok((cold, build.elapsed().as_micros() as u64))
            })
        } else {
            None
        };
        Some(Self {
            variant,
            worker,
            cache,
            launch_us: start.elapsed().as_micros() as u64,
        })
    }

    pub(super) fn finish(
        early: Option<Self>,
        platform: &Platform,
        variant: Variant,
    ) -> Result<Ready> {
        // A changed hint discards the batch, but the owner already paid to launch it.
        let launch_us = early.as_ref().map_or(0, |p| p.launch_us);
        let (mut cache, worker) = match early.filter(|p| p.variant == variant) {
            Some(p) => (p.cache, p.worker),
            None => (library::Cache::open(platform, variant), None),
        };
        let start = Instant::now();
        let ((programs, accumulate), build_us, join_us) = if let Some(worker) = worker {
            let (cold, build_us) = worker.join()?;
            let join_us = start.elapsed().as_micros() as u64;
            (
                batch::split(variant, cold.install(&mut cache)?),
                build_us,
                Some(join_us),
            )
        } else {
            let pipelines = batch::pipelines(&platform.device, variant, &mut cache)?;
            (pipelines, start.elapsed().as_micros() as u64, None)
        };
        Ok(Ready {
            programs,
            accumulate,
            report: cache.finish(),
            launch_us,
            build_us,
            join_us,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn dropped_upload_joins_and_discards_the_unpublished_result() {
        let (sent, received) = mpsc::channel::<()>();
        let worker = Worker::start(move || Ok(sent)).expect("start worker");
        drop(worker);
        assert_eq!(received.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }

    #[test]
    fn driver_errors_and_worker_panics_reach_the_owner() {
        let failure = Worker::start(|| Err::<(), _>(anyhow!("driver error"))).unwrap();
        assert_eq!(failure.join().unwrap_err().to_string(), "driver error");
        let panic = Worker::start(|| -> Result<()> { panic!("worker panic") }).unwrap();
        assert!(panic.join().unwrap_err().to_string().contains("panicked"));
    }
}
