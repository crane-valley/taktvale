use super::*;
use std::{
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread::{self, JoinHandle},
};

pub struct Published {
    pub input: Input,
    pub reply: Reply,
    pub camp: Camp,
    pub cursor: u64,
}

pub struct Host {
    tx: Option<SyncSender<Input>>,
    rx: Receiver<Result<Published>>,
    worker: Option<JoinHandle<()>>,
    pub busy: bool,
}

fn commit(s: &mut Store, input: Input) -> Result<Published> {
    let reply = s.step(&s.tip(), input)?;
    s.notify(&s.tip(), 4)?;
    Ok(Published {
        input,
        reply,
        camp: s.camp().clone(),
        cursor: s.cursor(),
    })
}

impl Host {
    pub fn start(mut s: Store) -> Result<Self> {
        let (tx, inputs) = mpsc::sync_channel(1);
        let (output, rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("settlement-writer".into())
            .spawn(move || {
                for input in inputs {
                    let result = commit(&mut s, input);
                    let failed = result.is_err();
                    if output.send(result).is_err() || failed {
                        break;
                    }
                }
            })?;
        Ok(Self {
            tx: Some(tx),
            rx,
            worker: Some(worker),
            busy: false,
        })
    }
    pub fn send(&mut self, input: Input) -> Result<()> {
        ensure!(!self.busy, "Another input is publishing");
        self.tx
            .as_ref()
            .context("Settlement writer is closed")?
            .try_send(input)
            .map_err(|_| anyhow::anyhow!("Settlement writer unavailable"))?;
        self.busy = true;
        Ok(())
    }
    pub fn poll(&mut self) -> Result<Option<Published>> {
        if !self.busy {
            return Ok(None);
        }
        match self.rx.try_recv() {
            Ok(result) => {
                self.busy = false;
                Ok(Some(result?))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => bail!("Settlement writer stopped unexpectedly"),
        }
    }
    pub fn finish(&mut self) -> Result<Option<Published>> {
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| anyhow::anyhow!("Settlement writer failed"))?;
        }
        self.poll()
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

pub fn local(c: &Camp, input: Input, automatic: bool) -> (Camp, Reply, Vec<Input>) {
    let mut next = c.clone();
    let reply = next.apply(input);
    let mut inputs = vec![input];
    if automatic {
        for _ in 0..4 {
            let Some(r) = next
                .progress()
                .into_iter()
                .find_map(|a| a.next_notification)
            else {
                break;
            };
            let ack = Input::Ack(r.request.id);
            next.apply(ack);
            inputs.push(ack);
        }
    }
    (next, reply, inputs)
}
