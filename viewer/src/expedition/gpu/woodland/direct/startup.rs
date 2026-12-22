//! Run independent CPU work alongside startup on the device owner.
use anyhow::{Result, anyhow};
use std::{thread, time::Instant};

pub(super) struct Ready<G, S> {
    pub owner: G,
    pub prepared: S,
    pub parallel: bool,
    pub wait_ns: u128,
}

pub(super) enum Task {
    Stream,
    Environment,
}

pub(super) fn run<G, S: Send>(
    task: Task,
    available: usize,
    prepare: impl Fn() -> Result<S> + Sync,
    upload: impl FnOnce(usize) -> Result<G>,
) -> Result<Ready<G, S>> {
    thread::scope(|scope| {
        // Leave at least one material worker to overlap reads with device creation.
        let (name, reserve) = match task {
            Task::Stream => ("stream", 0),
            Task::Environment => ("environment", 1),
        };
        let worker = if available > reserve {
            thread::Builder::new()
                .name(format!("fir-creek-{name}"))
                .spawn_scoped(scope, &prepare)
                .ok()
        } else {
            None
        };
        let parallel = worker.is_some();
        let device = upload(available - usize::from(parallel));
        let wait = Instant::now();
        // Join even on upload failure. Preserve the device error in that case.
        let (owner, prepared) = if let Some(worker) = worker {
            let result = worker.join();
            (
                device?,
                result.map_err(|_| anyhow!("Forest {name} preparation panicked"))??,
            )
        } else {
            (device?, prepare()?)
        };
        Ok(Ready {
            owner,
            prepared,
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
        let result = run(Task::Stream, 0, prepared, |workers| {
            assert_eq!(workers, 0);
            Err::<(), _>(anyhow!("upload failed"))
        });
        assert_eq!(result.err().unwrap().to_string(), "upload failed");
        let ready = run(Task::Stream, 0, prepared, |workers| {
            assert_eq!(workers, 0);
            uploaded.store(true, Ordering::Relaxed);
            Ok(5)
        })?;
        assert!(!ready.parallel);
        assert_eq!((ready.owner, ready.prepared), (5, 7));
        Ok(())
    }

    #[test]
    fn keeps_the_owner_local_and_reserves_one_worker() -> Result<()> {
        let owner = thread::current().id();
        let budget = Cell::new(0);
        let ready = run(
            Task::Stream,
            3,
            || Ok(thread::current().id()),
            |workers| {
                assert_eq!(thread::current().id(), owner);
                budget.set(workers);
                Ok(())
            },
        )?;
        assert!(ready.parallel);
        assert_ne!(ready.prepared, owner);
        assert_eq!(budget.get(), 2);
        Ok(())
    }

    #[test]
    fn environment_preserves_the_last_material_worker() -> Result<()> {
        let owner = thread::current().id();
        for available in 0..=3 {
            let ready = run(
                Task::Environment,
                available,
                || Ok(thread::current().id()),
                Ok,
            )?;
            assert_eq!(ready.parallel, available > 1);
            assert_eq!(ready.prepared == owner, !ready.parallel);
            assert_eq!(ready.owner + usize::from(ready.parallel), available);
        }
        Ok(())
    }

    #[test]
    fn joins_failed_preparation_and_keeps_the_upload_error() {
        let completed = AtomicBool::new(false);
        let prepare = || {
            completed.store(true, Ordering::Relaxed);
            Err::<(), _>(anyhow!("bad mesh"))
        };
        let result = run(Task::Stream, 1, prepare, |workers| {
            assert_eq!(workers, 0);
            Err::<(), _>(anyhow!("device failed"))
        });
        assert_eq!(result.err().unwrap().to_string(), "device failed");
        assert!(completed.load(Ordering::Relaxed));
        let result = run(Task::Stream, 1, prepare, |_| Ok(()));
        assert_eq!(result.err().unwrap().to_string(), "bad mesh");
    }
}
