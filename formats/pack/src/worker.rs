use super::{Batch, MAX_PRODUCTS, Pack};
use anyhow::{Context, Result, ensure};
use std::{
    io::{Read, Seek},
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread::{self, JoinHandle},
};

/// One persistent reader thread. At most one request can be queued, running
/// or waiting for pickup. The game chooses when to activate the returned data.
pub struct Worker {
    submit: Option<SyncSender<Vec<u32>>>,
    finished: Receiver<Result<Batch>>,
    thread: Option<JoinHandle<()>>,
    busy: bool,
}

impl<R: Read + Seek + Send + 'static> Pack<R> {
    /// Fix the active layers and staging budget for this worker's lifetime.
    pub fn worker(mut self, budget: usize) -> Result<Worker> {
        ensure!(budget != 0, "empty staging budget");
        let (submit, pending) = mpsc::sync_channel::<Vec<u32>>(1);
        let (done, finished) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("cooked-reader".into())
            .spawn(move || {
                while let Ok(roots) = pending.recv() {
                    if done.send(self.load(&roots, budget)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Worker {
            submit: Some(submit),
            finished,
            thread: Some(thread),
            busy: false,
        })
    }
}

impl Worker {
    /// True from successful submission until pickup, even if the result is ready.
    pub fn is_pending(&self) -> bool {
        self.busy
    }

    pub fn request(&mut self, roots: &[u32]) -> Result<()> {
        ensure!(!self.busy, "read already pending");
        ensure!(
            (1..=MAX_PRODUCTS).contains(&roots.len()),
            "invalid request size"
        );
        self.submit
            .as_ref()
            .context("reader stopped")?
            .try_send(roots.to_vec())
            .context("reader stopped")?;
        self.busy = true;
        Ok(())
    }

    /// Return None while idle or waiting. A failed batch also clears the pending state.
    pub fn poll(&mut self) -> Result<Option<Batch>> {
        match self.finished.try_recv() {
            Ok(result) => {
                self.busy = false;
                result.map(Some)
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => self.stopped(),
        }
    }

    pub fn wait(&mut self) -> Result<Batch> {
        ensure!(self.submit.is_some(), "reader stopped");
        ensure!(self.busy, "no pending read");
        self.busy = false;
        match self.finished.recv() {
            Ok(result) => result,
            Err(_) => self.stopped(),
        }
    }

    fn stopped<T>(&mut self) -> Result<T> {
        self.busy = false;
        self.submit = None;
        anyhow::bail!("reader stopped")
    }
}

#[test]
fn stopped_reader_clears_pending_for_both_pickup_paths() {
    for poll in [false, true] {
        let mut worker = Worker {
            submit: Some(mpsc::sync_channel(1).0),
            finished: mpsc::sync_channel(1).1,
            thread: None,
            busy: true,
        };
        let result = if poll {
            worker.poll().map(|_| ())
        } else {
            worker.wait().map(|_| ())
        };
        assert_eq!(result.unwrap_err().to_string(), "reader stopped");
        assert!(!worker.is_pending());
        assert_eq!(
            worker.request(&[1]).unwrap_err().to_string(),
            "reader stopped"
        );
        assert!(worker.poll().is_err());
        assert!(worker.wait().is_err());
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        drop(self.submit.take());
        if let Some(thread) = self.thread.take() {
            // The result channel has room for the sole outstanding read.
            let _ = thread.join();
        }
    }
}
