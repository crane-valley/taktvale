//! Prepare CPU geometry while the calling thread owns device and texture uploads.
use anyhow::{Result, anyhow};
use std::{thread, time::Instant};

pub(super) struct Ready<G, S> {
    pub device: G,
    pub stream: S,
    pub parallel: bool,
    pub wait_ns: u128,
}

// Reserve the calling thread and any stream worker before scheduling materials.
pub(super) fn run<G, S: Send>(
    threads: usize,
    prepare: impl Fn() -> Result<S> + Sync,
    upload: impl FnOnce(usize) -> Result<G>,
) -> Result<Ready<G, S>> {
    thread::scope(|scope| {
        let worker = if threads > 1 {
            thread::Builder::new()
                .name("fir-creek-stream".into())
                .spawn_scoped(scope, &prepare)
                .ok()
        } else {
            None
        };
        let parallel = worker.is_some();
        let device = upload(threads.saturating_sub(1 + usize::from(parallel)));
        let wait = Instant::now();
        // Join even on upload failure. Preserve the device error in that case.
        let (device, stream) = if let Some(worker) = worker {
            let stream = worker.join();
            (
                device?,
                stream.map_err(|_| anyhow!("Forest stream preparation panicked"))??,
            )
        } else {
            (device?, prepare()?)
        };
        Ok(Ready {
            device,
            stream,
            parallel,
            wait_ns: wait.elapsed().as_nanos(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        sync::atomic::{AtomicBool, Ordering},
    };

    #[test]
    fn one_thread_runs_upload_first_and_skips_geometry_on_failure() -> Result<()> {
        let uploaded = AtomicBool::new(false);
        let prepared = || {
            assert!(uploaded.load(Ordering::Relaxed));
            Ok(7)
        };
        let result = run(1, prepared, |workers| {
            assert_eq!(workers, 0);
            Err::<(), _>(anyhow!("upload failed"))
        });
        assert_eq!(result.err().unwrap().to_string(), "upload failed");
        let ready = run(1, prepared, |workers| {
            assert_eq!(workers, 0);
            uploaded.store(true, Ordering::Relaxed);
            Ok(5)
        })?;
        assert!(!ready.parallel);
        assert_eq!((ready.device, ready.stream), (5, 7));
        Ok(())
    }

    #[test]
    fn keeps_the_owner_local_and_reserves_one_worker() -> Result<()> {
        let owner = thread::current().id();
        let budget = Cell::new(0);
        let ready = run(
            4,
            || Ok(thread::current().id()),
            |workers| {
                assert_eq!(thread::current().id(), owner);
                budget.set(workers);
                Ok(())
            },
        )?;
        assert!(ready.parallel);
        assert_ne!(ready.stream, owner);
        assert_eq!(budget.get(), 2);
        Ok(())
    }

    #[test]
    fn joins_failed_preparation_and_keeps_the_upload_error() {
        let completed = AtomicBool::new(false);
        let prepare = || {
            completed.store(true, Ordering::Relaxed);
            Err::<(), _>(anyhow!("bad mesh"))
        };
        let result = run(2, prepare, |workers| {
            assert_eq!(workers, 0);
            Err::<(), _>(anyhow!("device failed"))
        });
        assert_eq!(result.err().unwrap().to_string(), "device failed");
        assert!(completed.load(Ordering::Relaxed));
        let result = run(2, prepare, |_| Ok(()));
        assert_eq!(result.err().unwrap().to_string(), "bad mesh");
    }
}
