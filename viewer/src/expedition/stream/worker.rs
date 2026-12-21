use super::*;
use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
};

pub const CAPACITY: usize = 6;
pub struct Worker {
    input: Option<SyncSender<usize>>,
    output: Receiver<Reply>,
    join: Option<JoinHandle<()>>,
}

pub struct Reply {
    pub key: usize,
    pub read: u64,
    pub data: Result<archive::Payload>,
}
impl Worker {
    pub fn new(archive: &Archive, chunks: Arc<[Patch]>) -> Result<Self> {
        let mut file = archive.file.try_clone()?;
        let (input, requests) = mpsc::sync_channel::<usize>(CAPACITY);
        let (responses, output) = mpsc::sync_channel(CAPACITY);
        let join = thread::Builder::new()
            .name("mesh-pages".into())
            .spawn(move || {
                while let Ok(key) = requests.recv() {
                    let mut read = 0;
                    let data = archive::read_page(&mut file, &chunks[key / 2], key % 2, &mut read);
                    if responses.send(Reply { key, read, data }).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            input: Some(input),
            output,
            join: Some(join),
        })
    }
    pub fn request(&self, key: usize) -> Result<()> {
        self.input
            .as_ref()
            .unwrap()
            .try_send(key)
            .context("Queue a mesh page")
    }
    pub fn receive(&self, wait: bool) -> Result<Option<Reply>> {
        if wait {
            return Ok(Some(self.output.recv()?));
        }
        match self.output.try_recv() {
            Ok(reply) => Ok(Some(reply)),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => bail!("Mesh reader stopped"),
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        // Outstanding requests, including queued replies, never exceed the reply capacity.
        drop(self.input.take());
        if let Some(thread) = self.join.take() {
            let _ = thread.join();
        }
    }
}
