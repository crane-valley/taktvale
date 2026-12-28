//! Read-only room clients. The outer relay and the inner host check the same
//! route independently. No plaintext observation port is opened for the caller.
use super::{Game, Identity, addresses, invalid, report, transport};
use crate::replication::{self, Receiver, Sample, Subscription, Update, View};
use serde::Serialize;
use serde_json::json;
use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

const REPLY: Duration = Duration::from_secs(30);

/// Client-side TCP payload through a completed response. Includes TLS records
/// on the outermost socket. Excludes TCP/IP headers, retransmits and teardown.
#[derive(Clone, Copy, Default, Debug, Serialize)]
pub struct TransportBytes {
    pub sent: u64,
    pub received: u64,
}

/// An authenticated read-only subscription to one invited viewpoint.
pub struct Observer {
    remote: Option<transport::Remote>,
    receiver: Receiver,
    game: Game,
    seat: u8,
    setup: TransportBytes,
    bytes: TransportBytes,
}

impl Observer {
    /// Use an observer-N directory, never a player's private directory.
    /// A relay adds an outer TLS layer around the connection to the host.
    pub fn connect(
        dir: &Path,
        endpoint: &str,
        relayed: bool,
        budget: usize,
    ) -> io::Result<(Self, Sample)> {
        let id = Identity::read(dir)?;
        let seat = id.observer()?;
        let game = id.game();
        let projection = match game {
            Game::Emberford => replication::Game::Emberford,
            Game::Alder | Game::Race => replication::Game::Alder,
        };
        let sub = Subscription::new(projection, seat, budget)?;
        let mut remote = transport::prepare(&id, &addresses(endpoint)?, relayed)?;
        transport::ready(&mut remote)?;
        let setup = remote.sock.wire().bytes;
        remote.sock.wire().wait(REPLY);
        let (receiver, sample) = Receiver::subscribe(&mut remote, sub)?;
        let bytes = remote.sock.wire().bytes;
        Ok((
            Self {
                remote: Some(remote),
                receiver,
                game,
                seat,
                setup,
                bytes,
            },
            sample,
        ))
    }

    pub fn seat(&self) -> u8 {
        self.seat
    }

    pub fn view(&self) -> &View {
        self.receiver.view().expect("Connected with a full image")
    }

    pub fn bytes(&self) -> TransportBytes {
        self.bytes
    }

    /// Retain the displayed view while requesting a new full image.
    pub fn request_full(&mut self) {
        self.receiver.request_full();
    }

    /// An error invalidates this stream but preserves the last verified view.
    /// Reconnect to start a new channel and history.
    pub fn poll(&mut self) -> io::Result<Sample> {
        let mut remote = self
            .remote
            .take()
            .ok_or_else(|| invalid("Reconnect to the observation feed"))?;
        remote.sock.wire().wait(REPLY);
        let sample = self.receiver.read_sample(&mut remote)?;
        self.bytes = remote.sock.wire().bytes;
        if sample.ended {
            transport::close(remote);
        } else {
            self.remote = Some(remote);
        }
        Ok(sample)
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        if let Some(remote) = self.remote.take() {
            transport::close(remote);
        }
    }
}

pub(super) fn run(
    dir: &Path,
    endpoint: &str,
    relayed: bool,
    budget: usize,
    limit: u32,
    full: bool,
) -> io::Result<()> {
    if !(1..=36_000).contains(&limit) {
        return Err(invalid("Expected 1 to 36000 observation samples"));
    }
    let start = Instant::now();
    let (mut observer, mut sample) = Observer::connect(dir, endpoint, relayed, budget)?;
    let first_us = start.elapsed().as_micros();
    let mut elapsed = first_us;
    let (mut payload, mut full_payload) = (0, 0);
    let (mut images, mut patches, mut idle, mut skipped) = (0, 0, 0, 0);
    for n in 1..=limit {
        match sample.update {
            Some(Update::Applied { baseline: 0, .. }) => images += 1,
            Some(Update::Applied { .. }) => patches += 1,
            Some(Update::NeedFull | Update::Stale) => skipped += 1,
            None => idle += 1,
        }
        payload += sample.payload_bytes;
        full_payload += observer.receiver.full_bytes();
        report(
            json!({"event":"observation","game":observer.game,"seat":observer.seat(),
            "sample":sample,"view":observer.view(),"transport":observer.bytes(),
            "elapsed_us":elapsed}),
        )?;
        if sample.ended || n == limit {
            return report(
                json!({"event":"observed","game":observer.game,"seat":observer.seat(),
                "relayed":relayed,"full":full,"budget":budget,"samples":n,"ended":sample.ended,
                "images":images,"patches":patches,"idle":idle,"skipped":skipped,
                "payload_bytes":payload,"full_view_bytes":full_payload,
                "framing_bytes":n as usize * (replication::ACK_BYTES + 2),
                "setup":observer.setup,"transport":observer.bytes(),"first_us":first_us}),
            );
        }
        if full {
            observer.request_full();
        }
        let poll = Instant::now();
        sample = observer.poll()?;
        elapsed = poll.elapsed().as_micros();
    }
    unreachable!()
}
