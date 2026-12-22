//! Bounded queues for independent snapshots. Only the caller can publish a result.
use serde::{Deserialize, Serialize};
use std::{
    io,
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Direct,
    Reverse,
    Late,
}

pub(crate) enum Ticket<T> {
    Ready(io::Result<T>),
    Sent(Receiver<io::Result<T>>),
}

impl<T> Ticket<T> {
    pub fn collect(self) -> io::Result<T> {
        match self {
            Self::Ready(v) => v,
            Self::Sent(rx) => rx.recv().map_err(|_| io::Error::other("Worker stopped"))?,
        }
    }
}

type Task = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub(crate) struct Workers {
    queue: Vec<SyncSender<Task>>,
    handles: Vec<JoinHandle<()>>,
    next: usize,
}

impl Workers {
    pub fn open(count: u8) -> io::Result<Self> {
        if count > 4 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Use zero to four workers",
            ));
        }
        let mut pool = Self::default();
        for index in 0..count {
            let (tx, rx) = mpsc::sync_channel::<Task>(5);
            pool.handles.push(
                thread::Builder::new()
                    .name(format!("ground-{index}"))
                    .spawn(move || {
                        while let Ok(task) = rx.recv() {
                            task();
                        }
                    })?,
            );
            pool.queue.push(tx);
        }
        Ok(pool)
    }

    pub fn count(&self) -> usize {
        self.queue.len()
    }

    pub fn send<T: Send + 'static>(
        &mut self,
        job: impl FnOnce() -> io::Result<T> + Send + 'static,
    ) -> io::Result<Ticket<T>> {
        if self.queue.is_empty() {
            return Ok(Ticket::Ready(job()));
        }
        // A completed job must never block another job while the authority
        // submits a larger batch or chooses to consume it in reverse.
        let (tx, rx) = mpsc::sync_channel(1);
        self.queue[self.next]
            .send(Box::new(move || {
                let _ = tx.send(job());
            }))
            .map_err(|_| io::Error::other("Job queue disconnected"))?;
        self.next = (self.next + 1) % self.queue.len();
        Ok(Ticket::Sent(rx))
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.queue.clear();
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}
